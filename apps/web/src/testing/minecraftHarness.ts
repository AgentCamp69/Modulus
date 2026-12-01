import { BuildClient, EnvironmentError } from "../build/BuildClient";
import type { JavaRelease } from "../build/protocol";
import { sampleResources, sampleSources } from "./sampleMod";

const parameters = new URLSearchParams(location.search);
const minecraft = parameters.get("minecraft") ?? "1.21.1";
const loader = parameters.get("loader") ?? "0.20.1";
const fabricApi = parameters.get("fabricApi") ?? "0.116.18+1.21.1";
const identifier = parameters.get("identifier") ?? "ResourceLocation";
const java = Number(parameters.get("java") ?? "21") as JavaRelease;

async function libraryFiles(): Promise<File[]> {
  const index = (await (await fetch("/fixtures/minecraft-libraries.json")).json()) as string[];
  return Promise.all(
    index.map(async (path) => {
      const response = await fetch(`/fixtures/minecraft-libraries/${path}`);
      return new File([await response.arrayBuffer()], path.split("/").pop() ?? path);
    }),
  );
}

function base64(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

async function main(): Promise<unknown> {
  const client = new BuildClient({
    compilerModule: "/toolchain/modulus-javac.wasm",
    compilerRuntime: "/toolchain/modulus-javac.wasm-runtime.js",
    platforms: { 21: "/toolchain/jdk21-platform.zip", 25: "/toolchain/jdk25-platform.zip" },
  });
  let ticks = 0;
  const heartbeat = setInterval(() => ticks++, 50);
  const progress: string[] = [];
  const target = { minecraft, loader, fabricApi };

  let missingWithoutImport: number | null = null;
  try {
    await client.prepareEnvironment(target, [], () => {});
  } catch (error) {
    if (error instanceof EnvironmentError) missingWithoutImport = error.missingLibraries.length;
    else throw error;
  }

  const files = await libraryFiles();
  const first = await client.prepareEnvironment(target, files, (step, detail) => progress.push(`${step}: ${detail}`));
  const second = await client.prepareEnvironment(target, [], () => {});

  const started = await client.build(
    {
      modId: "modulus_example",
      javaRelease: java,
      debugInfo: true,
      parameterNames: true,
      manifest: [["Fabric-Minecraft-Version", minecraft]],
      sources: sampleSources(identifier),
      classPath: [],
      useEnvironment: true,
    },
    sampleResources(minecraft, java),
    () => {},
  );
  const build = await started.result;
  clearInterval(heartbeat);
  const memory = crossOriginIsolated && "measureUserAgentSpecificMemory" in performance
    ? (await (performance as Performance & { measureUserAgentSpecificMemory(): Promise<{ bytes: number }> }).measureUserAgentSpecificMemory()).bytes
    : null;
  client.dispose();
  return {
    passed: build.summary.status === "succeeded" && missingWithoutImport !== null && missingWithoutImport > 0,
    minecraft,
    missingWithoutImport,
    importedFiles: files.length,
    environment: first.summary,
    firstPrepareMs: Math.round(first.durationMs),
    cachedPrepareMs: Math.round(second.durationMs),
    progress: progress.filter((line) => !line.startsWith("download:")).concat(progress.filter((line) => line.startsWith("download:")).slice(-1)),
    build: { status: build.summary.status, stage: build.summary.stage, message: build.summary.message, diagnostics: build.summary.diagnostics, findings: build.summary.findings, classes: build.summary.classes, durationMs: Math.round(build.durationMs) },
    memoryBytes: memory,
    mainThreadTicks: ticks,
    scenarios: build.jar ? [{ name: `browser-${minecraft}`, jarBase64: base64(build.jar) }] : [],
  };
}

const log = document.getElementById("log");
const result = main();
Object.assign(window, { modulusResult: result });
result.then(
  (report) => { if (log) log.textContent = JSON.stringify(report, null, 2); },
  (error: unknown) => { if (log) log.textContent = String(error instanceof Error ? error.stack : error); },
);
