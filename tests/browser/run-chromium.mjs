import { mkdir, writeFile } from "node:fs/promises";
import { dirname, resolve, sep } from "node:path";
import { defaultMounts, startServer, withPage } from "./chromium.mjs";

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

const page = process.argv[2] ?? "compiler-poc/";
const server = await startServer(defaultMounts());
try {
  const report = await withPage(`http://127.0.0.1:${server.address().port}/${page}`, async ({ evaluate, waitFor }) => {
    await waitFor("typeof window.modulusResult === 'object'", { description: "modulusResult" });
    return evaluate("window.modulusResult");
  });
  await extractOutputs(report, process.env.MODULUS_OUTPUT_DIR);
  console.log(JSON.stringify(report, null, 2));
  process.exitCode = report?.passed ? 0 : 1;
} finally {
  server.close();
}
