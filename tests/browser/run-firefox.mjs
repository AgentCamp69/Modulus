import { spawn } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { defaultMounts, startServer } from "./chromium.mjs";

const PREFERENCES = [
  ["browser.shell.checkDefaultBrowser", false],
  ["browser.startup.homepage_override.mstone", "ignore"],
  ["datareporting.policy.dataSubmissionEnabled", false],
  ["toolkit.telemetry.reportingpolicy.firstRun", false],
  ["browser.aboutwelcome.enabled", false],
  ["dom.storage_access.enabled", true],
];

async function waitForBiDi(browser) {
  let buffered = "";
  for await (const chunk of browser.stderr) {
    buffered += chunk;
    const match = buffered.match(/WebDriver BiDi listening on (ws:\/\/\S+)/);
    if (match) return `${match[1].replace(/\/$/, "")}/session`;
  }
  throw new Error(`Firefox exited before WebDriver BiDi started:\n${buffered}`);
}

function connect(url) {
  const socket = new WebSocket(url);
  const pending = new Map();
  let nextId = 1;
  socket.addEventListener("message", ({ data }) => {
    const message = JSON.parse(data);
    if (message.type === "event") {
      if (message.method === "log.entryAdded" && message.params.level === "error") console.error(`[page] ${message.params.text}`);
      return;
    }
    const waiter = pending.get(message.id);
    if (!waiter) return;
    pending.delete(message.id);
    message.type === "error" ? waiter.reject(new Error(`${message.error}: ${message.message}`)) : waiter.resolve(message.result);
  });
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = nextId++;
      pending.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params }));
    });
  return new Promise((ready, fail) => {
    socket.addEventListener("open", () => ready({ send, close: () => socket.close() }));
    socket.addEventListener("error", fail);
  });
}

export async function withFirefoxPage(url, task) {
  const profile = await mkdtemp(join(tmpdir(), "modulus-firefox-"));
  await writeFile(join(profile, "user.js"), PREFERENCES.map(([key, value]) => `user_pref(${JSON.stringify(key)}, ${JSON.stringify(value)});`).join("\n"));
  const browser = spawn(process.env.MODULUS_FIREFOX ?? "firefox", ["--headless", "--no-remote", "--remote-debugging-port=0", "--profile", profile, "about:blank"]);
  try {
    const bidi = await connect(await waitForBiDi(browser));
    await bidi.send("session.new", { capabilities: {} });
    await bidi.send("session.subscribe", { events: ["log.entryAdded"] });
    const { context } = await bidi.send("browsingContext.create", { type: "tab" });
    await bidi.send("browsingContext.navigate", { context, url, wait: "complete" });
    const evaluate = async (expression) => {
      const result = await bidi.send("script.evaluate", {
        expression: `(async () => JSON.stringify(await (${expression})))()`,
        target: { context },
        awaitPromise: true,
        resultOwnership: "none",
      });
      if (result.type === "exception") throw new Error(result.exceptionDetails.text);
      return result.result.value === undefined ? undefined : JSON.parse(result.result.value);
    };
    const userAgent = await evaluate("navigator.userAgent");
    return await task({ evaluate, userAgent });
  } finally {
    const exited = new Promise((done) => browser.once("exit", done));
    browser.kill();
    await exited;
    await rm(profile, { recursive: true, force: true, maxRetries: 5 });
  }
}

const page = process.argv[2] ?? "compiler-poc/";
const server = await startServer(defaultMounts());
try {
  const report = await withFirefoxPage(`http://127.0.0.1:${server.address().port}/${page}`, async ({ evaluate, userAgent }) => {
    const deadline = Date.now() + 30_000;
    while ((await evaluate("typeof window.modulusResult")) !== "object") {
      if (Date.now() > deadline) throw new Error(`page never published modulusResult: ${await evaluate("document.body.innerText.slice(0, 300)")}`);
      await new Promise((done) => setTimeout(done, 200));
    }
    const value = await evaluate("window.modulusResult");
    return { ...value, firefoxUserAgent: userAgent };
  });
  for (const scenario of report?.scenarios ?? []) {
    delete scenario.jarBase64;
    for (const output of scenario.result?.outputs ?? []) delete output.base64;
  }
  console.log(JSON.stringify(report, null, 2));
  process.exitCode = report?.passed ? 0 : 1;
} finally {
  server.close();
}
