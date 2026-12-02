import type {
  EnvironmentSummary,
  ProjectFile,
  ProjectOperation,
  ProjectResult,
  EnvironmentTarget,
  JavaRelease,
  ProjectBuild,
  RequiredLibrary,
  ResourceFile,
  ToolchainLocation,
  WorkerEvent,
  WorkerRequest,
} from "./protocol";
import type { BuildSummary } from "./summary";

export interface BuildProgress {
  stage: string;
  index: number;
  count: number;
}

export interface BuildResult {
  summary: BuildSummary;
  jar: Uint8Array | null;
  durationMs: number;
}

interface PendingBuild {
  resolve(result: BuildResult): void;
  reject(error: Error): void;
  onProgress: (progress: BuildProgress) => void;
}

const CANCEL_GRACE_MS = 1500;

export class EnvironmentError extends Error {
  constructor(message: string, readonly missingLibraries: RequiredLibrary[]) {
    super(message);
  }
}

interface PendingEnvironment {
  resolve(result: { summary: EnvironmentSummary; durationMs: number }): void;
  reject(error: Error): void;
  onProgress: (step: string, detail: string) => void;
}

function cancelledResult(stage: string | null): BuildResult {
  return {
    summary: {
      status: "cancelled",
      stage,
      message: "build cancelled; the compiler worker was restarted",
      diagnostics: [],
      findings: [],
      classes: [],
      jarSize: null,
    },
    jar: null,
    durationMs: 0,
  };
}

export class BuildClient {
  private worker: Worker | null = null;
  private ready: Promise<JavaRelease[]> | null = null;
  private readonly cancelFlag: SharedArrayBuffer | null =
    globalThis.crossOriginIsolated ? new SharedArrayBuffer(Int32Array.BYTES_PER_ELEMENT) : null;
  private readonly pending = new Map<number, PendingBuild>();
  private readonly classPath = new Map<string, ArrayBuffer>();
  private readonly lastStage = new Map<number, string>();
  private readonly environments = new Map<number, PendingEnvironment>();
  private readonly projectRequests = new Map<number, { resolve(result: ProjectResult): void; reject(error: Error): void }>();
  private nextBuildId = 1;

  constructor(private readonly toolchain: ToolchainLocation) {}

  get supportsCooperativeCancel(): boolean {
    return this.cancelFlag !== null;
  }

  start(): Promise<JavaRelease[]> {
    this.ready ??= this.spawn();
    return this.ready;
  }

  async setClassPathArchive(id: string, bytes: ArrayBuffer): Promise<void> {
    this.classPath.set(id, bytes);
    await this.start();
    await this.storeClassPath(id, bytes);
  }

  async removeClassPathArchive(id: string): Promise<void> {
    this.classPath.delete(id);
    await this.start();
    this.send({ type: "remove-classpath", id });
  }

  async build(project: ProjectBuild, resources: ResourceFile[], onProgress: (progress: BuildProgress) => void): Promise<{ buildId: number; result: Promise<BuildResult> }> {
    await this.start();
    const buildId = this.nextBuildId++;
    const result = new Promise<BuildResult>((resolve, reject) => {
      this.pending.set(buildId, { resolve, reject, onProgress });
    });
    const copies = resources.map((resource) => ({ path: resource.path, bytes: resource.bytes.slice(0) }));
    this.send({ type: "build", buildId, project, resources: copies }, copies.map((resource) => resource.bytes));
    return { buildId, result };
  }

  async project(operation: ProjectOperation): Promise<ProjectResult> {
    await this.start();
    const requestId = this.nextBuildId++;
    const result = new Promise<ProjectResult>((resolve, reject) => this.projectRequests.set(requestId, { resolve, reject }));
    this.send({ type: "project", requestId, operation });
    return result;
  }

  async buildProject(files: ProjectFile[], onProgress: (progress: BuildProgress) => void): Promise<{ buildId: number; result: Promise<BuildResult> }> {
    await this.start();
    const buildId = this.nextBuildId++;
    const result = new Promise<BuildResult>((resolve, reject) => {
      this.pending.set(buildId, { resolve, reject, onProgress });
    });
    const copies = files.map((file) => ({ path: file.path, bytes: file.bytes.slice(0) }));
    this.send({ type: "build-project", buildId, files: copies }, copies.map((file) => file.bytes));
    return { buildId, result };
  }

  cancelEnvironment(requestId: number): void {
    if (!this.environments.has(requestId)) return;
    if (this.cancelFlag) Atomics.store(new Int32Array(this.cancelFlag), 0, -requestId);
    setTimeout(() => {
      if (this.environments.has(requestId)) this.restart(-1);
    }, this.cancelFlag ? CANCEL_GRACE_MS : 0);
  }

  async prepareEnvironment(
    target: EnvironmentTarget,
    libraryFiles: File[],
    onProgress: (step: string, detail: string) => void,
    onStarted: (requestId: number) => void = () => {},
  ): Promise<{ summary: EnvironmentSummary; durationMs: number }> {
    await this.start();
    const requestId = this.nextBuildId++;
    onStarted(requestId);
    const result = new Promise<{ summary: EnvironmentSummary; durationMs: number }>((resolve, reject) => {
      this.environments.set(requestId, { resolve, reject, onProgress });
    });
    this.send({ type: "prepare-environment", requestId, target, libraryFiles });
    return result;
  }

  cancel(buildId: number): void {
    const build = this.pending.get(buildId);
    if (!build) return;
    if (this.cancelFlag) Atomics.store(new Int32Array(this.cancelFlag), 0, buildId);
    setTimeout(() => {
      if (this.pending.has(buildId)) this.restart(buildId);
    }, this.cancelFlag ? CANCEL_GRACE_MS : 0);
  }

  dispose(): void {
    this.worker?.terminate();
    this.worker = null;
    this.ready = null;
    for (const build of this.pending.values()) build.reject(new Error("build client disposed"));
    this.pending.clear();
    this.rejectRequests(new Error("build client disposed"));
  }

  private rejectRequests(error: Error): void {
    for (const request of this.projectRequests.values()) request.reject(error);
    this.projectRequests.clear();
    for (const environment of this.environments.values()) environment.reject(error);
    this.environments.clear();
  }

  private crashed(worker: Worker, message: string): void {
    if (this.worker !== worker) return; // an old worker that was already replaced
    worker.terminate();
    this.worker = null;
    this.ready = null;
    const error = new Error(`the compiler worker crashed: ${message}`);
    for (const build of this.pending.values()) build.reject(error);
    this.pending.clear();
    this.lastStage.clear();
    this.rejectRequests(error);
  }

  private restart(cancelledBuildId: number): void {
    const stage = this.lastStage.get(cancelledBuildId) ?? null;
    this.worker?.terminate();
    this.worker = null;
    this.ready = null;
    for (const [buildId, build] of this.pending) {
      if (buildId === cancelledBuildId) build.resolve(cancelledResult(stage));
      else build.reject(new Error("the compiler worker was restarted"));
    }
    this.pending.clear();
    this.rejectRequests(new Error("the compiler worker was restarted"));
    void this.start();
  }

  private spawn(): Promise<JavaRelease[]> {
    const worker = new Worker(new URL("../workers/build.worker.ts", import.meta.url), { type: "module" });
    this.worker = worker;
    const ready = new Promise<JavaRelease[]>((resolve, reject) => {
      worker.addEventListener("message", (event: MessageEvent<WorkerEvent>) => {
        if (event.data.type === "ready") resolve(event.data.releases);
        else if (event.data.type === "failure" && event.data.buildId === null) reject(new Error(event.data.message));
      });
      worker.addEventListener("error", (event) => reject(new Error(event.message || "compiler worker failed to start")));
    });
    // A crash after startup (uncaught error, Wasm trap, out of memory) used to leave every pending build and
    // request waiting forever. Fail them, and drop the worker so the next request starts a fresh one.
    worker.addEventListener("error", (event) => this.crashed(worker, event.message || "unknown error"));
    worker.addEventListener("message", (event: MessageEvent<WorkerEvent>) => this.receive(event.data));
    this.send({ type: "init", toolchain: this.toolchain, cancelFlag: this.cancelFlag });
    return ready.then(async (releases) => {
      for (const [id, bytes] of this.classPath) await this.storeClassPath(id, bytes);
      return releases;
    });
  }

  private storeClassPath(id: string, bytes: ArrayBuffer): Promise<void> {
    const worker = this.worker;
    if (!worker) return Promise.reject(new Error("compiler worker is not running"));
    return new Promise((resolve) => {
      const listener = (event: MessageEvent<WorkerEvent>) => {
        if (event.data.type === "classpath-stored" && event.data.id === id) {
          worker.removeEventListener("message", listener);
          resolve();
        }
      };
      worker.addEventListener("message", listener);
      this.send({ type: "set-classpath", id, bytes: bytes.slice(0) });
    });
  }

  private receive(event: WorkerEvent): void {
    switch (event.type) {
      case "stage": {
        this.lastStage.set(event.buildId, event.stage);
        this.pending.get(event.buildId)?.onProgress({ stage: event.stage, index: event.index, count: event.count });
        return;
      }
      case "finished": {
        const build = this.pending.get(event.buildId);
        this.pending.delete(event.buildId);
        this.lastStage.delete(event.buildId);
        build?.resolve({
          summary: event.summary,
          jar: event.jar ? new Uint8Array(event.jar) : null,
          durationMs: event.durationMs,
        });
        return;
      }
      case "failure": {
        if (event.buildId === null) return;
        const build = this.pending.get(event.buildId);
        this.pending.delete(event.buildId);
        build?.reject(new Error(event.message));
        return;
      }
      case "environment-progress":
        this.environments.get(event.requestId)?.onProgress(event.step, event.detail);
        return;
      case "environment-ready": {
        const pending = this.environments.get(event.requestId);
        this.environments.delete(event.requestId);
        pending?.resolve({ summary: event.summary, durationMs: event.durationMs });
        return;
      }
      case "environment-failed": {
        const pending = this.environments.get(event.requestId);
        this.environments.delete(event.requestId);
        pending?.reject(new EnvironmentError(event.message, event.missingLibraries));
        return;
      }
      case "project-result":
      case "project-failed": {
        const pending = this.projectRequests.get(event.requestId);
        this.projectRequests.delete(event.requestId);
        if (event.type === "project-result") pending?.resolve(event.result);
        else pending?.reject(new Error(event.message));
        return;
      }
      case "ready":
      case "classpath-stored":
        return;
    }
  }

  private send(request: WorkerRequest, transfer: Transferable[] = []): void {
    if (!this.worker) throw new Error("compiler worker is not running");
    this.worker.postMessage(request, transfer);
  }
}
