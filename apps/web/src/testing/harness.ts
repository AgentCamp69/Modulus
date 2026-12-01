import { BuildClient } from "../build/BuildClient";
import type { BuildResult } from "../build/BuildClient";
import type { JavaRelease, ProjectBuild, ResourceFile } from "../build/protocol";

const EXAMPLE_MOD = `package com.example.modulus;

import net.fabricmc.api.ModInitializer;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class ExampleMod implements ModInitializer {
    public static final String MOD_ID = "modulus_example";
    private static final Logger LOGGER = LoggerFactory.getLogger(MOD_ID);

    record Greeting(String target) {}

    @Override
    public void onInitialize() {
        LOGGER.info("Hello, {}", new Greeting("world").target());
    }
}
`;

const CLASS_PATH = [
  { id: "net.fabricmc:fabric-loader:0.19.5", url: "/fixtures/fabric-loader.jar" },
  { id: "org.slf4j:slf4j-api", url: "/fixtures/slf4j-api.jar" },
];

interface ScenarioReport {
  name: string;
  passed: boolean;
  problems: string[];
  status: string;
  stage: string | null;
  stages: string[];
  durationMs: number;
  jarBase64?: string;
  details: unknown;
}

const encoder = new TextEncoder();

function metadata(entrypoint: string): ResourceFile {
  const json = JSON.stringify({
    schemaVersion: 1,
    id: "modulus_example",
    version: "1.0.0",
    name: "MODULUS Example",
    environment: "*",
    entrypoints: { main: [entrypoint] },
    depends: { fabricloader: ">=0.16.0", java: ">=21" },
  }, null, 2);
  return { path: "fabric.mod.json", bytes: encoder.encode(json).buffer };
}

function project(release: JavaRelease, source: string): ProjectBuild {
  return {
    modId: "modulus_example",
    javaRelease: release,
    debugInfo: true,
    parameterNames: true,
    manifest: [["Fabric-Minecraft-Version", "1.21.1"]],
    sources: [{ path: "com/example/modulus/ExampleMod.java", text: source }],
    classPath: CLASS_PATH.map((entry) => entry.id),
    useEnvironment: false,
  };
}

function resources(entrypoint: string): ResourceFile[] {
  return [
    metadata(entrypoint),
    { path: "assets/modulus_example/lang/en_us.json", bytes: encoder.encode("{}").buffer },
  ];
}

function base64(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

async function run(
  client: BuildClient,
  name: string,
  buildProject: ProjectBuild,
  files: ResourceFile[],
  check: (result: BuildResult) => string[],
  cancelAfter?: string,
): Promise<ScenarioReport> {
  const stages: string[] = [];
  let buildId = 0;
  const started = await client.build(buildProject, files, (progress) => {
    stages.push(progress.stage);
    if (cancelAfter === progress.stage) client.cancel(buildId);
  });
  buildId = started.buildId;
  if (cancelAfter === "immediately") client.cancel(buildId);
  const result = await started.result;
  const problems = check(result);
  const report: ScenarioReport = {
    name,
    passed: problems.length === 0,
    problems,
    status: result.summary.status,
    stage: result.summary.stage,
    stages,
    durationMs: Math.round(result.durationMs),
    details: { message: result.summary.message, diagnostics: result.summary.diagnostics, findings: result.summary.findings, classes: result.summary.classes, jarSize: result.summary.jarSize },
  };
  if (result.jar) report.jarBase64 = base64(result.jar);
  return report;
}

function expectSuccess(result: BuildResult): string[] {
  const problems: string[] = [];
  if (result.summary.status !== "succeeded") problems.push(`status ${result.summary.status}: ${result.summary.message}`);
  if (!result.jar || result.jar.byteLength !== result.summary.jarSize) problems.push("jar missing or size mismatch");
  const expected = ["com/example/modulus/ExampleMod$Greeting.class", "com/example/modulus/ExampleMod.class"];
  if (JSON.stringify([...result.summary.classes].sort()) !== JSON.stringify(expected)) problems.push(`classes ${result.summary.classes}`);
  if (result.summary.findings.length) problems.push(`findings ${JSON.stringify(result.summary.findings)}`);
  return problems;
}

function expectFailure(stage: string, predicate: (result: BuildResult) => boolean): (result: BuildResult) => string[] {
  return (result) => {
    const problems: string[] = [];
    if (result.summary.status !== "failed") problems.push(`status ${result.summary.status}`);
    if (result.summary.stage !== stage) problems.push(`stage ${result.summary.stage}`);
    if (result.jar) problems.push("jar produced for failed build");
    if (!predicate(result)) problems.push("unexpected details");
    return problems;
  };
}

function expectCancelled(result: BuildResult): string[] {
  return result.summary.status === "cancelled" && !result.jar ? [] : [`status ${result.summary.status}`];
}

async function main(): Promise<unknown> {
  const client = new BuildClient({
    compilerModule: "/toolchain/modulus-javac.wasm",
    compilerRuntime: "/toolchain/modulus-javac.wasm-runtime.js",
    platforms: { 21: "/toolchain/jdk21-platform.zip", 25: "/toolchain/jdk25-platform.zip" },
  });
  let ticks = 0;
  const heartbeat = setInterval(() => ticks++, 50);
  const startedAt = performance.now();
  const releases = await client.start();
  const workerReadyMs = Math.round(performance.now() - startedAt);
  for (const entry of CLASS_PATH) {
    const response = await fetch(entry.url);
    await client.setClassPathArchive(entry.id, await response.arrayBuffer());
  }

  const brokenSource = EXAMPLE_MOD.replace('new Greeting("world").target()', "new Greeting(42)");
  const scenarios: ScenarioReport[] = [];
  scenarios.push(await run(client, "java21-build", project(21, EXAMPLE_MOD), resources("com.example.modulus.ExampleMod"), expectSuccess));
  scenarios.push(await run(client, "java21-rebuild", project(21, EXAMPLE_MOD), resources("com.example.modulus.ExampleMod"), expectSuccess));
  scenarios.push(await run(client, "java25-build", project(25, EXAMPLE_MOD), resources("com.example.modulus.ExampleMod"), expectSuccess));
  scenarios.push(await run(client, "compile-error", project(21, brokenSource), resources("com.example.modulus.ExampleMod"),
    expectFailure("compile", (r) => r.summary.diagnostics.some((d) => d.severity === "error" && d.file === "com/example/modulus/ExampleMod.java" && d.line === 15))));
  scenarios.push(await run(client, "validation-error", project(21, EXAMPLE_MOD), resources("com.example.modulus.ExampleMod$Greeting"),
    expectFailure("validate", (r) => r.summary.findings.some((f) => f.message.includes("does not implement net/fabricmc/api/ModInitializer")))));
  scenarios.push(await run(client, "cancel-during-build", project(21, EXAMPLE_MOD), resources("com.example.modulus.ExampleMod"), expectCancelled, "compile"));
  scenarios.push(await run(client, "build-after-cancel", project(21, EXAMPLE_MOD), resources("com.example.modulus.ExampleMod"), expectSuccess));
  clearInterval(heartbeat);
  client.dispose();

  return {
    passed: scenarios.every((scenario) => scenario.passed),
    crossOriginIsolated,
    cooperativeCancel: client.supportsCooperativeCancel,
    releases,
    workerReadyMs,
    mainThreadTicks: ticks,
    elapsedMs: Math.round(performance.now() - startedAt),
    scenarios,
  };
}

const log = document.getElementById("log");
const result = main();
Object.assign(window, { modulusResult: result });
result.then(
  (report) => { if (log) log.textContent = JSON.stringify(report, null, 2); },
  (error: unknown) => { if (log) log.textContent = String(error); },
);
