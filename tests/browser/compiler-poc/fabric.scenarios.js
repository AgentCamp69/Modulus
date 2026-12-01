const EXAMPLE_MOD = `package com.example.modulus;

import net.fabricmc.api.ModInitializer;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class ExampleMod implements ModInitializer {
    public static final String MOD_ID = "modulus_example";
    private static final Logger LOGGER = LoggerFactory.getLogger(MOD_ID);

    @Override
    public void onInitialize() {
        LOGGER.info("Hello from {}", MOD_ID);
    }
}
`;

const MISSING_API = `package com.example.modulus;

import net.fabricmc.api.ModInitializer;

public final class Broken implements ModInitializer {
    @Override
    public void onInitialise() {
    }
}
`;

const libraries = [
  { id: "net.fabricmc:fabric-loader:0.19.5", url: "/fixtures/fabric-loader.jar" },
  { id: "org.slf4j:slf4j-api", url: "/fixtures/slf4j-api.jar" },
];
const withMinecraft = [
  { id: "net.minecraft:minecraft-merged:1.21.11", url: "/fixtures/minecraft.jar" },
  ...libraries,
  { id: "net.fabricmc.fabric-api:fabric-lifecycle-events-v1", url: "/fixtures/fabric-lifecycle-events.jar" },
];

export const scenarios = [
  { name: "fabric-entrypoint-small-classpath", release: 21, classPath: libraries,
    sources: { "com/example/modulus/ExampleMod.java": EXAMPLE_MOD } },
  { name: "fabric-entrypoint-full-minecraft-classpath", release: 21, classPath: withMinecraft,
    sources: { "com/example/modulus/ExampleMod.java": EXAMPLE_MOD } },
  { name: "fabric-wrong-override", release: 21, classPath: libraries,
    sources: { "com/example/modulus/Broken.java": MISSING_API } },
];

export function check(scenario, result) {
  const problems = [];
  const errors = result.diagnostics.filter((d) => d.severity === "error");
  if (scenario.name === "fabric-wrong-override") {
    if (result.successful) problems.push("expected failure");
    const codes = errors.map((d) => d.code);
    if (!codes.includes("compiler.err.does.not.override.abstract")) problems.push(`codes ${codes}`);
    if (!codes.includes("compiler.err.method.does.not.override.superclass")) problems.push(`codes ${codes}`);
    return problems;
  }
  if (!result.successful) problems.push(`expected success: ${JSON.stringify(errors)}`);
  const paths = result.outputs.map((o) => o.path);
  if (JSON.stringify(paths) !== JSON.stringify(["com/example/modulus/ExampleMod.class"])) {
    problems.push(`outputs ${paths}`);
  }
  if (result.outputs.some((o) => o.major !== 65)) problems.push("wrong class version");
  return problems;
}
