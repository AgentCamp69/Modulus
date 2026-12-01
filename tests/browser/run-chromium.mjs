import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, extname, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const here = resolve(fileURLToPath(new URL(".", import.meta.url)));
const repository = resolve(here, "../..");
const mounts = [
  ["/toolchain/", join(repository, "apps/web/public/toolchain")],
  ...(process.env.MODULUS_FIXTURES ? [["/fixtures/", resolve(process.env.MODULUS_FIXTURES)]] : []),
  ["/", process.env.MODULUS_SITE ? resolve(process.env.MODULUS_SITE) : here],
];
const contentTypes = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".wasm": "application/wasm",
  ".zip": "application/zip",
  ".json": "application/json",
};

function resolveRequest(pathname) {
  for (const [prefix, root] of mounts) {
    if (!pathname.startsWith(prefix)) continue;
    const target = normalize(join(root, decodeURIComponent(pathname.slice(prefix.length))));
    if (target === root || target.startsWith(root + sep)) return target;
  }
  return null;
}

function startServer() {
  const server = createServer(async (request, response) => {
    const pathname = new URL(request.url, "http://localhost").pathname;
    const file = resolveRequest(pathname.endsWith("/") ? pathname + "index.html" : pathname);
    try {
      if (!file) throw new Error("outside mounts");
      const body = await readFile(file);
      const isolation = process.env.MODULUS_NO_ISOLATION
        ? {}
        : { "Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp" };
      response.writeHead(200, {
        "Content-Type": contentTypes[extname(file)] ?? "application/octet-stream",
        "Cache-Control": "no-store",
        ...isolation,
      });
      response.end(body);
    } catch {
      response.writeHead(404).end();
    }
  });
  return new Promise((ready) => server.listen(0, "127.0.0.1", () => ready(server)));
}

async function waitForDevTools(process) {
  let buffered = "";
  for await (const chunk of process.stderr) {
    buffered += chunk;
    const match = buffered.match(/DevTools listening on (ws:\/\/\S+)/);
    if (match) return match[1];
  }
  throw new Error(`browser exited before DevTools started:\n${buffered}`);
}

function connect(url, onEvent) {
  const socket = new WebSocket(url);
  const pending = new Map();
  let nextId = 1;
  socket.addEventListener("message", ({ data }) => {
    const message = JSON.parse(data);
    if (message.method) {
      onEvent(message);
      return;
    }
    const waiter = pending.get(message.id);
    if (!waiter) return;
    pending.delete(message.id);
    message.error ? waiter.reject(new Error(message.error.message)) : waiter.resolve(message.result);
  });
  const send = (method, params = {}, sessionId) =>
    new Promise((resolve, reject) => {
      const id = nextId++;
      pending.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params, sessionId }));
    });
  return new Promise((ready, fail) => {
    socket.addEventListener("open", () => ready({ send, close: () => socket.close() }));
    socket.addEventListener("error", fail);
  });
}

function reportPageEvent({ method, params }) {
  if (method === "Runtime.consoleAPICalled") {
    const text = params.args.map((arg) => arg.value ?? arg.description ?? "").join(" ");
    console.error(`[page ${params.type}] ${text}`);
  } else if (method === "Runtime.exceptionThrown") {
    const details = params.exceptionDetails;
    console.error(`[page exception] ${details.exception?.description ?? details.text}`);
  }
}

async function extractOutputs(report, directory) {
  for (const scenario of report?.scenarios ?? []) {
    if (scenario.jarBase64) {
      if (directory) {
        const target = resolve(directory, `${scenario.name}.jar`);
        await mkdir(dirname(target), { recursive: true });
        await writeFile(target, Buffer.from(scenario.jarBase64, "base64"));
      }
      delete scenario.jarBase64;
    }
    for (const output of scenario.result?.outputs ?? []) {
      if (directory && output.base64) {
        const target = resolve(directory, scenario.name, output.path);
        if (!target.startsWith(resolve(directory) + sep)) continue;
        await mkdir(dirname(target), { recursive: true });
        await writeFile(target, Buffer.from(output.base64, "base64"));
      }
      delete output.base64;
    }
  }
}

async function main() {
  const page = process.argv[2] ?? "compiler-poc/";
  const browserBinary = process.env.MODULUS_BROWSER ?? "chromium";
  const server = await startServer();
  const profile = await mkdtemp(join(tmpdir(), "modulus-browser-"));
  const browser = spawn(browserBinary, [
    "--headless=new",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--remote-debugging-port=0",
    `--user-data-dir=${profile}`,
    "about:blank",
  ]);
  try {
    const devtools = await connect(await waitForDevTools(browser), reportPageEvent);
    const { targetId } = await devtools.send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await devtools.send("Target.attachToTarget", { targetId, flatten: true });
    await devtools.send("Runtime.enable", {}, sessionId);
    await devtools.send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: false, flatten: true },
      sessionId);
    await devtools.send("Page.enable", {}, sessionId);
    await devtools.send("Page.navigate", { url: `http://127.0.0.1:${server.address().port}/${page}` }, sessionId);
    const evaluate = (expression, awaitPromise = false) =>
      devtools.send("Runtime.evaluate", { expression, awaitPromise, returnByValue: true }, sessionId);
    const deadline = Date.now() + 30_000;
    while ((await evaluate("typeof window.modulusResult")).result?.value !== "object") {
      if (Date.now() > deadline) {
        const state = await evaluate("JSON.stringify({ href: location.href, readyState: document.readyState, "
          + "body: document.body?.innerText?.slice(0, 500) })");
        throw new Error(`page never published modulusResult: ${state.result?.value}`);
      }
      await new Promise((wait) => setTimeout(wait, 100));
    }
    const evaluation = await evaluate("window.modulusResult", true);
    if (evaluation.exceptionDetails) {
      throw new Error(evaluation.exceptionDetails.exception?.description ?? "page threw");
    }
    const report = evaluation.result.value;
    await extractOutputs(report, process.env.MODULUS_OUTPUT_DIR);
    console.log(JSON.stringify(report, null, 2));
    devtools.close();
    process.exitCode = report?.passed ? 0 : 1;
  } finally {
    const exited = new Promise((done) => browser.once("exit", done));
    browser.kill();
    await exited;
    server.close();
    await rm(profile, { recursive: true, force: true, maxRetries: 5 });
  }
}

await main();
