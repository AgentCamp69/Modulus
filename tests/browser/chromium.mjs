import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { extname, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const here = resolve(fileURLToPath(new URL(".", import.meta.url)));
export const repository = resolve(here, "../..");

const contentTypes = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".zip": "application/zip",
  ".json": "application/json",
  ".ttf": "font/ttf",
};

export function defaultMounts() {
  return [
    ["/toolchain/", join(repository, "apps/web/public/toolchain")],
    ...(process.env.MODULUS_FIXTURES ? [["/fixtures/", resolve(process.env.MODULUS_FIXTURES)]] : []),
    ["/", process.env.MODULUS_SITE ? resolve(process.env.MODULUS_SITE) : here],
  ];
}

export function startServer(mounts, { isolated = !process.env.MODULUS_NO_ISOLATION, spaFallback = null } = {}) {
  const resolveRequest = (pathname) => {
    for (const [prefix, root] of mounts) {
      if (!pathname.startsWith(prefix)) continue;
      const target = normalize(join(root, decodeURIComponent(pathname.slice(prefix.length))));
      if (target === root || target.startsWith(root + sep)) return target;
    }
    return null;
  };
  const server = createServer(async (request, response) => {
    const pathname = new URL(request.url, "http://localhost").pathname;
    const candidates = [pathname.endsWith("/") ? `${pathname}index.html` : pathname, ...(spaFallback ? [spaFallback] : [])];
    for (const candidate of candidates) {
      const file = resolveRequest(candidate);
      if (!file) continue;
      try {
        const body = await readFile(file);
        const isolation = isolated ? { "Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp" } : {};
        response.writeHead(200, { "Content-Type": contentTypes[extname(file)] ?? "application/octet-stream", "Cache-Control": "no-store", ...isolation });
        response.end(body);
        return;
      } catch {
        continue;
      }
    }
    response.writeHead(404).end();
  });
  return new Promise((ready) => server.listen(0, "127.0.0.1", () => ready(server)));
}

async function waitForDevTools(browser) {
  let buffered = "";
  for await (const chunk of browser.stderr) {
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

export function logPageEvent({ method, params }) {
  if (method === "Runtime.consoleAPICalled" && (params.type === "error" || process.env.MODULUS_VERBOSE)) {
    console.error(`[page ${params.type}] ${params.args.map((arg) => arg.value ?? arg.description ?? "").join(" ")}`);
  } else if (method === "Runtime.exceptionThrown") {
    console.error(`[page exception] ${params.exceptionDetails.exception?.description ?? params.exceptionDetails.text}`);
  }
}

export async function withPage(url, task, { onEvent = logPageEvent, profile: existingProfile = null } = {}) {
  const profile = existingProfile ?? (await mkdtemp(join(tmpdir(), "modulus-browser-")));
  const browser = spawn(process.env.MODULUS_BROWSER ?? "chromium", [
    "--headless=new",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--window-size=1440,900",
    "--remote-debugging-port=0",
    `--user-data-dir=${profile}`,
    "about:blank",
  ]);
  const listeners = new Set();
  try {
    const devtools = await connect(await waitForDevTools(browser), (event) => {
      onEvent(event);
      for (const listener of listeners) listener(event);
    });
    const { targetId } = await devtools.send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await devtools.send("Target.attachToTarget", { targetId, flatten: true });
    const send = (method, params = {}) => devtools.send(method, params, sessionId);
    await send("Runtime.enable");
    await send("Page.enable");
    await send("DOM.enable");
    await send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
    await send("Page.navigate", { url });
    const page = createPage(send, devtools, listeners);
    return await task(page);
  } finally {
    const exited = new Promise((done) => browser.once("exit", done));
    browser.kill();
    await exited;
    if (!existingProfile) await rm(profile, { recursive: true, force: true, maxRetries: 5 });
  }
}

function createPage(send, devtools, listeners) {
  const evaluate = async (expression, awaitPromise = true) => {
    const result = await send("Runtime.evaluate", { expression, awaitPromise, returnByValue: true });
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
    return result.result.value;
  };
  const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
  const waitFor = async (expression, { timeout = 30_000, description = expression } = {}) => {
    const deadline = Date.now() + timeout;
    for (;;) {
      const value = await evaluate(expression).catch(() => undefined);
      if (value) return value;
      if (Date.now() > deadline) throw new Error(`timed out waiting for ${description}`);
      await sleep(150);
    }
  };
  const byText = (selector, text) => `Array.from(document.querySelectorAll(${JSON.stringify(selector)})).find((element) => (element.textContent.trim() === ${JSON.stringify(text)} || element.firstChild?.textContent?.trim() === ${JSON.stringify(text)}) && !element.disabled)`;
  return {
    send,
    devtools,
    evaluate,
    waitFor,
    sleep,
    listen(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    async click(selector, text) {
      await waitFor(`!!(${text === undefined ? `document.querySelector(${JSON.stringify(selector)})` : byText(selector, text)})`, { description: `${selector} "${text ?? ""}"` });
      await evaluate(`(${text === undefined ? `document.querySelector(${JSON.stringify(selector)})` : byText(selector, text)}).click()`);
    },
    async setValue(selector, value) {
      await waitFor(`!!document.querySelector(${JSON.stringify(selector)})`);
      await evaluate(`(() => {
        const element = document.querySelector(${JSON.stringify(selector)});
        const prototype = element instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
        Object.getOwnPropertyDescriptor(prototype, "value").set.call(element, ${JSON.stringify(value)});
        element.dispatchEvent(new Event(element instanceof HTMLSelectElement ? "change" : "input", { bubbles: true }));
      })()`);
    },
    async setFiles(selector, files) {
      const { root } = await send("DOM.getDocument", { depth: -1, pierce: true });
      const { nodeId } = await send("DOM.querySelector", { nodeId: root.nodeId, selector });
      if (!nodeId) throw new Error(`no element ${selector}`);
      await send("DOM.setFileInputFiles", { nodeId, files });
    },
    async key(key, code, modifiers = 0, windowsVirtualKeyCode = 0) {
      await send("Input.dispatchKeyEvent", { type: "keyDown", key, code, modifiers, windowsVirtualKeyCode });
      await send("Input.dispatchKeyEvent", { type: "keyUp", key, code, modifiers, windowsVirtualKeyCode });
    },
    async type(text) {
      await send("Input.insertText", { text });
    },
    async screenshot(path) {
      const { data } = await send("Page.captureScreenshot", { format: "png" });
      const { writeFile } = await import("node:fs/promises");
      await writeFile(path, Buffer.from(data, "base64"));
    },
    async reload() {
      await send("Page.reload", { ignoreCache: true });
    },
  };
}
