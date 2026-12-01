import { execFileSync } from "node:child_process";
import { mkdir, mkdtemp, readdir, readFile, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { repository, startServer, withPage } from "./chromium.mjs";

const fixtures = process.env.MODULUS_FIXTURES ? resolve(process.env.MODULUS_FIXTURES) : null;
const output = resolve(process.env.MODULUS_OUTPUT_DIR ?? (await mkdtemp(join(tmpdir(), "modulus-ide-"))));
if (!fixtures) throw new Error("set MODULUS_FIXTURES to a folder containing minecraft-libraries/ and minecraft-libraries.json");
await mkdir(output, { recursive: true });

const CTRL = 2;
const SHIFT = 8;
const results = [];
let step = "start";

function check(name, condition, detail = "") {
  results.push({ name, passed: Boolean(condition), detail });
  console.log(`${condition ? "  ok  " : "  FAIL"} ${name}${detail ? ` — ${detail}` : ""}`);
}

async function waitForDownload(directory, suffix, timeout = 30_000) {
  const deadline = Date.now() + timeout;
  for (;;) {
    const files = (await readdir(directory).catch(() => [])).filter((name) => name.endsWith(suffix));
    if (files.length > 0) {
      const path = join(directory, files[0]);
      const before = (await stat(path)).size;
      await new Promise((done) => setTimeout(done, 300));
      if ((await stat(path)).size === before && before > 0) return path;
    }
    if (Date.now() > deadline) throw new Error(`no ${suffix} download in ${directory}`);
    await new Promise((done) => setTimeout(done, 200));
  }
}

const BROKEN = `package com.example.acceptance_mod;

import net.fabricmc.api.ModInitializer;
import net.minecraft.world.item.Items;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class AcceptanceMod implements ModInitializer {
    public static final Logger LOGGER = LoggerFactory.getLogger("acceptance_mod");

    @Override
    public void onInitialize() {
        int count = Items.DIAMOND;
        LOGGER.info("count {}", count);
    }
}
`;

const FIXED = `package com.example.acceptance_mod;

import net.fabricmc.api.ModInitializer;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.item.Items;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class AcceptanceMod implements ModInitializer {
    public static final Logger LOGGER = LoggerFactory.getLogger("acceptance_mod");

    @Override
    public void onInitialize() {
        LOGGER.info("MODULUS acceptance edit {}", BuiltInRegistries.ITEM.getKey(Items.DIAMOND));
    }
}
`;

const libraryIndex = JSON.parse(await readFile(join(fixtures, "minecraft-libraries.json"), "utf8"));
const libraryFiles = libraryIndex.map((path) => join(fixtures, "minecraft-libraries", path));
const server = await startServer([
  ["/toolchain/", join(repository, "apps/web/public/toolchain")],
  ["/", join(repository, "apps/web/dist")],
]);
const url = `http://127.0.0.1:${server.address().port}/`;
const timings = {};

try {
  await withPage(url, async (page) => {
    try {
      await run(page);
    } catch (error) {
      await page.screenshot(join(output, `failure-${step}.png`)).catch(() => undefined);
      throw error;
    }
  });
} catch (error) {
  check(`failed during ${step}`, false, error.message);
} finally {
  server.close();
}

async function run(page) {
  {
    const { evaluate, waitFor, click, setValue, setFiles, key, type, screenshot, sleep } = page;
    await page.devtools.send("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: output, eventsEnabled: true });
    const text = (selector) => evaluate(`document.querySelector(${JSON.stringify(selector)})?.innerText ?? ""`);
    const log = () => text(".log");
    const replaceEditorText = async (source) => {
      const box = await evaluate(`(() => { const r = document.querySelector(".monaco-editor .view-lines").getBoundingClientRect(); return { x: r.left + 40, y: r.top + 10 }; })()`);
      for (const type of ["mousePressed", "mouseReleased"]) {
        await page.send("Input.dispatchMouseEvent", { type, x: box.x, y: box.y, button: "left", clickCount: 1 });
      }
      await key("a", "KeyA", CTRL, 65);
      await key("Delete", "Delete", 0, 46);
      await type(source);
    };
    const save = () => key("s", "KeyS", CTRL, 83);
    const build = () => key("B", "KeyB", CTRL | SHIFT, 66);
    const lastLogLineMatches = async (pattern, timeout) =>
      waitFor(`/${pattern}/.test(document.querySelector(".log")?.innerText ?? "")`, { timeout, description: pattern });

    step = "open";
    await waitFor(`document.querySelector(".start")?.textContent.includes("Projects")`);
    check("1. MODULUS opens in the browser", true);

    step = "create";
    await click("button", "New project");
    await setValue(".dialog input", "Acceptance Mod");
    await waitFor(`Array.from(document.querySelector(".dialog select")?.options ?? []).some((option) => option.value === "1.21.1")`, { timeout: 60_000 });
    await setValue(".dialog select", "1.21.1");
    await waitFor(`document.querySelector(".dialog input[readonly]")?.value.startsWith("Java 21")`, { timeout: 60_000 });
    await waitFor(`Array.from(document.querySelectorAll(".dialog select")).every((s) => s.value)`, { timeout: 60_000 });
    await click("button", "Create project");
    await waitFor(`!!document.querySelector(".workspace")`);
    await waitFor(`document.querySelector(".tab.active")?.innerText.includes("AcceptanceMod.java")`);
    await waitFor(`document.querySelector(".view-lines")?.innerText.replace(/\u00a0/g, " ").includes("implements ModInitializer")`);
    check("2. Create a Fabric project", true, "template opened in Monaco");
    await screenshot(join(output, "workspace.png"));

    step = "edit";
    await replaceEditorText(BROKEN);
    await waitFor(`!!document.querySelector(".tab.active .dirty")`, { description: "dirty indicator" });
    check("3. Edit Java in Monaco (dirty indicator shown)", true);
    await save();
    await waitFor(`!document.querySelector(".tab.active .dirty")`, { description: "saved" });
    check("4. Save the project file", true);

    step = "version";
    const selected = await evaluate(`document.querySelector('select[aria-label="Minecraft version"]').value`);
    check("5. Supported Minecraft version selected", selected === "1.21.1", selected);

    step = "dependencies";
    let started = Date.now();
    await build();
    await waitFor(`/\\d+ libraries are missing/.test(document.querySelector(".panel-body .notice.error")?.innerText ?? "")`, { timeout: 120_000 });
    const missingCount = Number((await text(".panel-body")).match(/(\d+) libraries are missing/)?.[1]);
    check("6a. Missing Minecraft libraries reported", missingCount > 0, `${missingCount} missing`);
    started = Date.now();
    await setFiles('input[type="file"][accept=".jar"]', libraryFiles);
    await waitFor(`document.querySelector(".status")?.innerText.startsWith("Environment ready")`, { timeout: 600_000, description: "environment ready" });
    timings.prepareMs = Date.now() - started;
    const environment = await text(".panel-body");
    check("6b. Dependencies resolved after library import", environment.includes("prepared, every artifact checksum-verified"), `${timings.prepareMs} ms`);
    await click(".panel-tabs button", "Dependencies");
    await sleep(300);
    await screenshot(join(output, "dependencies.png"));

    step = "compile-error";
    started = Date.now();
    await build();
    await waitFor(`document.querySelector(".status")?.innerText.startsWith("Build failed")`, { timeout: 300_000 });
    timings.failedBuildMs = Date.now() - started;
    const problems = await text(".panel-body");
    check("7/8. Compile in the browser and show real diagnostics", /incompatible types/.test(problems) && /AcceptanceMod\.java:13/.test(problems), problems.split("\n").slice(0, 3).join(" | "));
    await click(".problem");
    await waitFor(`!!document.querySelector(".monaco-editor .squiggly-error")`, { description: "error squiggle" });
    check("8b. Diagnostic marker shown in the editor", true);
    await screenshot(join(output, "problems.png"));

    step = "build";
    await replaceEditorText(FIXED);
    await save();
    started = Date.now();
    await build();
    await waitFor(`document.querySelector(".status")?.innerText.startsWith("Built")`, { timeout: 300_000 });
    timings.successfulBuildMs = Date.now() - started;
    check("9. Build and validate a Fabric JAR", (await log()).includes("validation passed"), await text(".status"));
    await screenshot(join(output, "built.png"));

    step = "download";
    await click("button", "Download JAR");
    const jar = await waitForDownload(output, ".jar");
    const listing = execFileSync("unzip", ["-l", jar], { encoding: "utf8" });
    execFileSync("unzip", ["-t", jar]);
    const extract = join(output, "jar");
    await rm(extract, { recursive: true, force: true });
    execFileSync("unzip", ["-qo", jar, "-d", extract]);
    const bytecode = execFileSync("/usr/lib/jvm/java-25-openjdk/bin/javap", ["-c", "-p", "-cp", extract, "com.example.acceptance_mod.AcceptanceMod"], { encoding: "utf8" });
    check(
      "10. Download the resulting JAR",
      listing.includes("fabric.mod.json") && /class_1802|class_7923/.test(bytecode) && !bytecode.includes("net/minecraft/world/item/Items"),
      `${jar.split("/").pop()}, intermediary references present`,
    );

    step = "retarget";
    await setValue('select[aria-label="Minecraft version"]', "26.1.2");
    await lastLogLineMatches("Retargeted to Minecraft 26.1.2", 60_000);
    started = Date.now();
    await build();
    await waitFor(`/\\d+ libraries are missing/.test(document.querySelector(".panel-body .notice.error")?.innerText ?? "")`, { timeout: 300_000 });
    const missing26 = Number((await text(".panel-body")).match(/(\d+) libraries are missing/)?.[1]);
    check("5b. Retarget to 26.1.2 reports the libraries that version still needs", missing26 > 0, `${missing26} missing`);
    await setFiles('input[type="file"][accept=".jar"]', libraryFiles);
    await waitFor(`document.querySelector(".status")?.innerText.startsWith("Environment ready")`, { timeout: 600_000, description: "26.1.2 environment" });
    await build();
    await waitFor(`document.querySelector(".status")?.innerText.startsWith("Built")`, { timeout: 300_000 });
    timings.retargetBuildMs = Date.now() - started;
    await click(".panel-tabs button", "Build output");
    check("5c. Build for Minecraft 26.1.2 (Java 25)", (await log()).includes("for Minecraft 26.1.2 (Java 25)"), `${timings.retargetBuildMs} ms including environment preparation`);

    step = "reload";
    await page.reload();
    await waitFor(`document.querySelector(".start")?.innerText.includes("Acceptance Mod")`);
    await click(".project-row .open");
    await waitFor(`document.querySelector(".view-lines")?.innerText.replace(/\u00a0/g, " ").includes("MODULUS acceptance edit")`, { timeout: 60_000 });
    await click(".panel-tabs button", "Build history");
    const history = await text(".panel-body");
    check("11. Reopen the project without losing files", history.includes("succeeded") && history.includes("failed"), "edited source and build history restored");

    step = "export-import";
    await click("button", "Export project ZIP");
    const archive = await waitForDownload(output, ".zip");
    await click("button", "MODULUS");
    await waitFor(`!!document.querySelector(".start")`);
    await setFiles('input[type="file"][accept=".zip,application/zip"]', [archive]);
    await waitFor(`!!document.querySelector(".workspace")`, { timeout: 60_000 });
    await waitFor(`document.querySelector(".view-lines")?.innerText.replace(/\u00a0/g, " ").includes("MODULUS acceptance edit")`, { timeout: 60_000 });
    check("Export and re-import a project ZIP", true);

    step = "rename-delete";
    await click("button", "MODULUS");
    await waitFor(`document.querySelectorAll(".project-row").length === 2`);
    await click(".project-row button", "Rename");
    await setValue(".dialog input", "Imported Copy");
    await click(".dialog button", "Rename");
    await waitFor(`document.querySelector(".start").innerText.includes("Imported Copy")`);
    await click(".project-row button", "Delete");
    await click(".dialog button", "Delete project");
    await waitFor(`document.querySelectorAll(".project-row").length === 1`);
    check("Rename and delete projects with confirmation", true);
    await screenshot(join(output, "start-after.png"));
  }
}

const passed = results.every((result) => result.passed);
console.log(JSON.stringify({ passed, timings, output }, null, 2));
process.exitCode = passed ? 0 : 1;
