import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFile, mkdir, readFile, stat, writeFile } from "node:fs/promises";
import { basename, join, resolve } from "node:path";
import { createInterface } from "node:readline/promises";
import { fileURLToPath } from "node:url";

const EULA_URL = "https://aka.ms/MinecraftEULA";
const ACCEPT_PHRASE = "I ACCEPT THE MINECRAFT EULA";
const ACCEPT_FLAG = "--i-accept-the-minecraft-eula";
const META = "https://meta.fabricmc.net/v2";
const MAVEN = "https://maven.fabricmc.net";
const TIMEOUT_MS = 10 * 60 * 1000;
const EXPECTATION_GRACE_MS = 60 * 1000;
const here = fileURLToPath(new URL(".", import.meta.url));

function options() {
  const values = { java: process.env.JAVA ?? "java", mods: [] };
  const args = process.argv.slice(2);
  for (let index = 0; index < args.length; index++) {
    const key = args[index];
    if (key === ACCEPT_FLAG) values.acceptedByFlag = true;
    else if (key === "--mod") values.mods.push(resolve(args[++index]));
    else if (key.startsWith("--")) values[key.slice(2)] = args[++index];
  }
  for (const required of ["minecraft", "loader", "fabric-api"]) {
    if (!values[required]) throw new Error(`missing --${required}`);
  }
  if (values.mods.length === 0) throw new Error("pass the mod under test with --mod <jar>");
  return values;
}

async function fetchBytes(url) {
  if (!url.startsWith("https://")) throw new Error(`refusing non-HTTPS URL ${url}`);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  return Buffer.from(await response.arrayBuffer());
}

async function exists(path) {
  return stat(path).then(() => true, () => false);
}

async function fabricMaven(coordinatePath, destination) {
  if (await exists(destination)) return;
  const bytes = await fetchBytes(`${MAVEN}/${coordinatePath}`);
  const expected = (await fetchBytes(`${MAVEN}/${coordinatePath}.sha1`)).toString().trim().split(/\s+/)[0];
  const actual = createHash("sha1").update(bytes).digest("hex");
  if (actual !== expected) throw new Error(`${coordinatePath}: SHA-1 ${actual} does not match ${expected}`);
  await writeFile(destination, bytes);
}

async function requireEulaAcceptance(directory, acceptedByFlag) {
  const eula = join(directory, "eula.txt");
  if ((await exists(eula)) && /^eula=true$/m.test(await readFile(eula, "utf8"))) {
    console.log(`EULA previously accepted by the operator (${eula}).`);
    return;
  }
  console.log("");
  console.log("This test starts a Minecraft server, which requires accepting the Minecraft End User License Agreement.");
  console.log(`Read it here: ${EULA_URL}`);
  console.log("");
  let accepted = false;
  if (acceptedByFlag) {
    accepted = true;
    console.log(`Accepted by the operator through ${ACCEPT_FLAG}.`);
  } else if (process.stdin.isTTY) {
    const prompt = createInterface({ input: process.stdin, output: process.stdout });
    const answer = await prompt.question(`Type "${ACCEPT_PHRASE}" to accept, or anything else to stop: `);
    prompt.close();
    accepted = answer.trim() === ACCEPT_PHRASE;
  } else {
    console.log(`No interactive terminal. To accept the EULA yourself, rerun with ${ACCEPT_FLAG}.`);
  }
  if (!accepted) {
    console.log("EULA not accepted; the server will not be started.");
    process.exit(2);
  }
  await writeFile(eula, `#Accepted by the operator on ${new Date().toISOString()} after reviewing ${EULA_URL}\neula=true\n`);
}

function runServer(java, directory, launcher, expectations) {
  return new Promise((resolveRun) => {
    const seen = new Map(expectations.map((pattern) => [pattern, false]));
    const problems = [];
    const server = spawn(java, ["-Xmx2G", "-jar", launcher, "nogui"], { cwd: directory, stdio: ["pipe", "pipe", "pipe"] });
    let reachedDone = false;
    let stopping = false;
    let graceTimer = null;
    const stop = () => {
      if (stopping) return;
      stopping = true;
      if (graceTimer) clearTimeout(graceTimer);
      server.stdin.write("stop\n");
    };
    const timer = setTimeout(() => {
      problems.push("timed out");
      server.kill("SIGKILL");
    }, TIMEOUT_MS);
    const handleLine = (line) => {
      process.stdout.write(`  | ${line}\n`);
      for (const pattern of seen.keys()) if (line.includes(pattern)) seen.set(pattern, true);
      if (/Mixin apply.*failed|Could not execute entrypoint|Incompatible mods found|Exception in thread/.test(line)) problems.push(line);
      if (line.includes("Done (")) {
        reachedDone = true;
        graceTimer = setTimeout(stop, EXPECTATION_GRACE_MS);
      }
      if (reachedDone && [...seen.values()].every(Boolean)) stop();
    };
    let buffered = "";
    const consume = (chunk) => {
      buffered += chunk;
      let newline;
      while ((newline = buffered.indexOf("\n")) >= 0) {
        handleLine(buffered.slice(0, newline).trimEnd());
        buffered = buffered.slice(newline + 1);
      }
    };
    server.stdout.on("data", consume);
    server.stderr.on("data", consume);
    server.on("exit", (code) => {
      clearTimeout(timer);
      if (graceTimer) clearTimeout(graceTimer);
      resolveRun({ code, seen: Object.fromEntries(seen), problems, reachedDone });
    });
  });
}

async function main() {
  const settings = options();
  const directory = join(here, "work", `${settings.minecraft}-${settings.loader}`);
  const mods = join(directory, "mods");
  await mkdir(mods, { recursive: true });

  const installers = JSON.parse((await fetchBytes(`${META}/versions/installer`)).toString());
  const installer = installers.find((entry) => entry.stable)?.version;
  const launcher = `fabric-server-mc.${settings.minecraft}-loader.${settings.loader}-launcher.${installer}.jar`;
  if (!(await exists(join(directory, launcher)))) {
    const url = `${META}/versions/loader/${settings.minecraft}/${settings.loader}/${installer}/server/jar`;
    await writeFile(join(directory, launcher), await fetchBytes(url));
  }
  const fabricApi = `fabric-api-${settings["fabric-api"]}.jar`;
  await fabricMaven(`net/fabricmc/fabric-api/fabric-api/${settings["fabric-api"]}/${fabricApi}`, join(mods, fabricApi));
  for (const mod of settings.mods) await copyFile(mod, join(mods, basename(mod)));
  await writeFile(join(directory, "server.properties"), "online-mode=false\nspawn-protection=0\nmax-players=1\nview-distance=4\nsimulation-distance=4\n");

  await requireEulaAcceptance(directory, settings.acceptedByFlag === true);

  const expectations = (settings.expect ?? "").split("|").filter(Boolean);
  console.log(`Starting Fabric ${settings.loader} on Minecraft ${settings.minecraft} with ${settings.mods.map((m) => basename(m)).join(", ")}`);
  const result = await runServer(settings.java, directory, launcher, expectations);
  const missing = Object.entries(result.seen).filter(([, found]) => !found).map(([pattern]) => pattern);
  const passed = result.reachedDone && missing.length === 0 && result.problems.length === 0;
  const report = { minecraft: settings.minecraft, loader: settings.loader, fabricApi: settings["fabric-api"], mods: settings.mods.map((m) => basename(m)), exitCode: result.code, reachedDone: result.reachedDone, expectations: result.seen, problems: result.problems, passed };
  await writeFile(join(directory, "load-test-report.json"), JSON.stringify(report, null, 2));
  console.log(JSON.stringify(report, null, 2));
  process.exit(passed ? 0 : 1);
}

await main();
