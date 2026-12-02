import { load } from "/toolchain/modulus-javac.wasm-runtime.js";

let compilerPromise = null;
const loadedPlatforms = new Map();

async function compilerInstance() {
  if (!compilerPromise) {
    compilerPromise = load("/toolchain/modulus-javac.wasm").then((module) => module.exports);
  }
  return compilerPromise;
}

async function platformBytes(release) {
  if (!loadedPlatforms.has(release)) {
    const response = await fetch(`/toolchain/jdk${release}-platform.zip`);
    loadedPlatforms.set(release, new Int8Array(await response.arrayBuffer()));
  }
  return loadedPlatforms.get(release);
}

function classMajor(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return { magic: view.getUint32(0) >>> 0, major: view.getUint16(6) };
}

async function addClassPath(compiler, classPath) {
  let classes = 0;
  let bytes = 0;
  for (const { id, url } of classPath) {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`classpath ${url}: HTTP ${response.status}`);
    const archive = new Int8Array(await response.arrayBuffer());
    bytes += archive.byteLength;
    classes += compiler.addClassPathArchive(id, archive);
  }
  return { classes, bytes };
}

async function compile({ release, sources, classPath = [] }) {
  const started = performance.now();
  const exports = await compilerInstance();
  const compiler = exports.createCompiler();
  const loaded = performance.now();
  compiler.setPlatform(await platformBytes(release));
  const platformReady = performance.now();
  const classPathStats = await addClassPath(compiler, classPath);
  for (const [path, text] of Object.entries(sources)) {
    compiler.putSource(path, text);
  }
  const prepared = performance.now();
  const coldResult = compiler.compile(release, true, true);
  const coldDone = performance.now();
  const result = compiler.compile(release, true, true);
  const warmDone = performance.now();

  const outputs = Array.from(result.outputPaths, (path) => {
    const bytes = compiler.outputFile(path);
    const binary = Array.from(new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength), (b) =>
      String.fromCharCode(b)).join("");
    return { path, size: bytes.byteLength, ...classMajor(bytes), base64: btoa(binary) };
  });
  const diagnostics = Array.from(result.diagnostics, (d) => ({
    severity: d.severity,
    code: d.code,
    message: d.message,
    file: d.file,
    line: d.line,
    column: d.column,
  }));
  return {
    successful: result.successful,
    coldSuccessful: coldResult.successful,
    diagnostics,
    outputs,
    classPath: classPathStats,
    timings: {
      moduleLoadMs: Math.round(loaded - started),
      platformLoadMs: Math.round(platformReady - loaded),
      classPathLoadMs: Math.round(prepared - platformReady),
      coldCompileMs: Math.round(coldDone - prepared),
      warmCompileMs: Math.round(warmDone - coldDone),
    },
  };
}

self.onmessage = async ({ data }) => {
  try {
    self.postMessage({ id: data.id, ok: true, value: await compile(data) });
  } catch (error) {
    self.postMessage({ id: data.id, ok: false, error: `${error} ${error?.message ?? ""} ${error?.stack ?? ""}` });
  }
};
