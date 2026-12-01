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

async function compile({ release, sources }) {
  const started = performance.now();
  const exports = await compilerInstance();
  const compiler = exports.createCompiler();
  const loaded = performance.now();
  compiler.setPlatform(await platformBytes(release));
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
    timings: {
      moduleLoadMs: Math.round(loaded - started),
      platformLoadMs: Math.round(prepared - loaded),
      coldCompileMs: Math.round(coldDone - prepared),
      warmCompileMs: Math.round(warmDone - coldDone),
    },
  };
}

self.onmessage = async ({ data }) => {
  try {
    self.postMessage({ id: data.id, ok: true, value: await compile(data) });
  } catch (error) {
    self.postMessage({ id: data.id, ok: false, error: String(error?.stack ?? error) });
  }
};
