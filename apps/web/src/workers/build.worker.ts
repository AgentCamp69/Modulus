import initEngine, { Engine } from "../engine/generated/modulus_engine";
import type { BuildMonitorHost, BuildOutcome } from "../engine/generated/modulus_engine";
import type { JavaRelease, ToolchainLocation, WorkerEvent, WorkerRequest } from "../build/protocol";
import { parseBuildSummary } from "../build/summary";
import { MissingLibrariesError, prepareEnvironment } from "./environment";
import { TeaVmJavacHost } from "./javacHost";
import { bundleOf, runProjectOperation, transferablesOf } from "./projectOperations";
import { loadCompilerModule } from "./teavm";

declare const self: DedicatedWorkerGlobalScope;

let engine: Engine | null = null;
let cancelFlag: Int32Array | null = null;

function post(event: WorkerEvent, transfer: Transferable[] = []): void {
  self.postMessage(event, transfer);
}

async function fetchBytes(url: string): Promise<Uint8Array> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  return new Uint8Array(await response.arrayBuffer());
}

async function initialise(toolchain: ToolchainLocation, flag: SharedArrayBuffer | null): Promise<void> {
  cancelFlag = flag ? new Int32Array(flag) : null;
  const releases = Object.keys(toolchain.platforms).map(Number) as JavaRelease[];
  const [compilerModule, platformBytes] = await Promise.all([
    loadCompilerModule(toolchain.compilerRuntime, toolchain.compilerModule),
    Promise.all(releases.map(async (release) => [release, await fetchBytes(toolchain.platforms[release] ?? "")] as const)),
    initEngine(),
  ]);
  engine = new Engine(new TeaVmJavacHost(compilerModule, new Map(platformBytes)));
  post({ type: "ready", releases });
}

function requireEngine(): Engine {
  if (!engine) throw new Error("build worker is not initialised");
  return engine;
}

function monitorFor(buildId: number): BuildMonitorHost {
  return {
    stageStarted(stage, index, count) {
      post({ type: "stage", buildId, stage, index, count });
    },
    isCancelled() {
      return cancelFlag !== null && Atomics.load(cancelFlag, 0) === buildId;
    },
  };
}

function finish(buildId: number, started: number, outcome: BuildOutcome): void {
  try {
    const summary = parseBuildSummary(outcome.summary);
    const jar = outcome.takeJar();
    const buffer = jar ? jar.slice().buffer : null;
    post({ type: "finished", buildId, summary, jar: buffer, durationMs: performance.now() - started }, buffer ? [buffer] : []);
  } finally {
    outcome.free();
  }
}

function build(request: Extract<WorkerRequest, { type: "build" }>): void {
  const current = requireEngine();
  const started = performance.now();
  current.clearResources();
  for (const resource of request.resources) {
    current.setResource(resource.path, new Uint8Array(resource.bytes));
  }
  finish(request.buildId, started, current.build(JSON.stringify(request.project), monitorFor(request.buildId)));
}

function buildProject(request: Extract<WorkerRequest, { type: "build-project" }>): void {
  const current = requireEngine();
  const started = performance.now();
  const bundle = bundleOf(request.files);
  try {
    finish(request.buildId, started, current.buildProject(bundle, monitorFor(request.buildId)));
  } finally {
    bundle.free();
  }
}

async function handle(request: WorkerRequest): Promise<void> {
  switch (request.type) {
    case "init":
      await initialise(request.toolchain, request.cancelFlag);
      return;
    case "set-classpath":
      requireEngine().setClassPathArchive(request.id, new Uint8Array(request.bytes));
      post({ type: "classpath-stored", id: request.id });
      return;
    case "remove-classpath":
      requireEngine().removeClassPathArchive(request.id);
      return;
    case "build":
      build(request);
      return;
    case "build-project":
      buildProject(request);
      return;
    case "project": {
      try {
        const result = runProjectOperation(request.operation);
        post({ type: "project-result", requestId: request.requestId, result }, transferablesOf(result));
      } catch (error) {
        post({ type: "project-failed", requestId: request.requestId, message: error instanceof Error ? error.message : String(error) });
      }
      return;
    }
    case "prepare-environment": {
      const started = performance.now();
      try {
        const summary = await prepareEnvironment(requireEngine(), request.target, request.libraryFiles, monitorFor(-request.requestId), (progress) =>
          post({ type: "environment-progress", requestId: request.requestId, step: progress.step, detail: progress.detail }),
        );
        post({ type: "environment-ready", requestId: request.requestId, summary, durationMs: performance.now() - started });
      } catch (error) {
        post({
          type: "environment-failed",
          requestId: request.requestId,
          message: error instanceof Error ? error.message : String(error),
          missingLibraries: error instanceof MissingLibrariesError ? error.missing : [],
        });
      }
      return;
    }
  }
}

self.onmessage = (event: MessageEvent<WorkerRequest>) => {
  const request = event.data;
  handle(request).catch((error: unknown) => {
    post({
      type: "failure",
      buildId: request.type === "build" ? request.buildId : null,
      message: error instanceof Error ? error.message : String(error),
    });
  });
};
