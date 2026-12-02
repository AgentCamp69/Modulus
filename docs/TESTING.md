# Testing

## Test artifacts

Real-artifact tests need Minecraft JARs, mappings, libraries and Fabric artifacts. Fetch them once, verified against Mojang's and Fabric's checksums, into `~/.cache/modulus-test-artifacts` (override with `MODULUS_TEST_ARTIFACTS`):

```
python3 -I scripts/fetch-test-artifacts.py
```

That directory works as both `MODULUS_MAPPING_ARTIFACTS` and `MODULUS_FIXTURES` below.

## Rust

```
cargo test --workspace
cargo clippy --workspace --all-targets
```

The class file corpus test is ignored by default. Point it at any directory tree of `.class` files:

```
MODULUS_CLASS_CORPUS=/path/to/extracted/classes cargo test -p modulus-classfile --test corpus -- --ignored --nocapture
```

Corpora used so far: JDK 25 `java.base`, `java.desktop` and `jdk.compiler` (`jimage extract`), the Minecraft 1.21.11 merged JAR, both platform archives, and classes produced by the browser compiler.

## Compiler toolchain

Requires JDK 25 to run Gradle; JDK 21 and JDK 25 installations are located through Gradle toolchains to build the platform archives.

```
cd toolchains/compiler
JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew hostCheck stageToolchain
```

`hostCheck` runs the compiler session on the JVM for Java 21 and Java 25. `stageToolchain` builds `modulus-javac.wasm`, its runtime and both platform archives into `apps/web/public/toolchain/` (not committed).

## Browser

After `stageToolchain`:

```
node tests/browser/run-chromium.mjs compiler-poc/
```

The runner serves the test pages with cross-origin isolation headers, starts headless Chromium (`MODULUS_BROWSER` overrides the binary), and prints the page's JSON report. The exit code is non-zero if any scenario fails. Set `MODULUS_OUTPUT_DIR` to write the class files the browser produced, then run them on real JVMs:

```
MODULUS_OUTPUT_DIR=/tmp/poc node tests/browser/run-chromium.mjs compiler-poc/
java -cp /tmp/poc/java21-valid demo.Main
```

The Fabric suite needs real JARs, served from a local directory that is never committed:

```
MODULUS_FIXTURES=/path/to/jars node tests/browser/run-chromium.mjs 'compiler-poc/?suite=fabric'
```

The directory must contain `fabric-loader.jar`, `slf4j-api.jar`, `minecraft.jar` and `fabric-lifecycle-events.jar` (see `tests/browser/compiler-poc/fabric.scenarios.js`).

## Engine in the browser

Builds the Rust engine, the web bundle, then runs the harness that drives `BuildClient` → worker → engine → javac → JAR:

```
./scripts/build-engine.sh
(cd apps/web && npm ci && npm run build)
MODULUS_SITE=apps/web/dist MODULUS_FIXTURES=/path/to/jars node tests/browser/run-chromium.mjs harness.html
MODULUS_NO_ISOLATION=1 MODULUS_SITE=apps/web/dist MODULUS_FIXTURES=/path/to/jars node tests/browser/run-chromium.mjs harness.html
```

The second run serves the page without cross-origin isolation, which exercises cancellation by worker termination instead of the shared flag. `MODULUS_OUTPUT_DIR` writes every JAR the browser produced. Scenarios: Java 21 build, warm rebuild, Java 25 build, compile error, validation error, cancellation, build after cancellation.

## Core pipeline on the host

`cargo test -p modulus-core` runs the full pipeline with a test-only backend that shells out to a real `javac` (`MODULUS_HOST_JAVAC`, default `/usr/lib/jvm/java-25-openjdk/bin/javac`).

## Minecraft environments

Native, against real artifacts (`MODULUS_MAPPING_ARTIFACTS` must contain the Mojang and Fabric files described in `COMPATIBILITY.md`, plus a `minecraft-libraries` folder in launcher layout):

```
MODULUS_MAPPING_ARTIFACTS=/path cargo test --release -p modulus-mappings --test real_mappings -- --ignored --nocapture
MODULUS_MAPPING_ARTIFACTS=/path cargo test --release -p modulus-remapper --test real_remap -- --ignored --nocapture
MODULUS_MAPPING_ARTIFACTS=/path cargo test --release -p modulus-core --test minecraft -- --ignored --nocapture --test-threads 1
cargo test -p modulus-resolver --test network -- --ignored
```

The last two download from Fabric Maven (cached under `$MODULUS_MAPPING_ARTIFACTS/http-cache`). The `minecraft` test builds the sample mod for 1.21.1, 1.21.11 and 26.1.2 with a host `javac` and fails if an obfuscated member name reaches the output.

In Chromium, with `MODULUS_FIXTURES` containing `minecraft-libraries/` and `minecraft-libraries.json` (a JSON array of relative JAR paths):

```
MODULUS_SITE=apps/web/dist MODULUS_FIXTURES=/path MODULUS_OUTPUT_DIR=/tmp/mods node tests/browser/run-chromium.mjs 'minecraft-harness.html?minecraft=1.21.1&fabricApi=0.116.18%2B1.21.1&identifier=ResourceLocation&java=21'
```

## Fabric load test

`tests/fabric-load/run-server.mjs` starts a real Fabric dedicated server with Fabric API and the mod under test, waits for the mod's log lines and `Done (`, then stops the server. It requires the operator to accept the Minecraft EULA (https://aka.ms/MinecraftEULA) by typing the acceptance phrase on a terminal or by passing `--i-accept-the-minecraft-eula` themselves. It never accepts the EULA on its own.

```
JAVA=/usr/lib/jvm/java-21-openjdk/bin/java node tests/fabric-load/run-server.mjs --minecraft 1.21.1 --loader 0.20.1 --fabric-api 0.116.18+1.21.1 --mod tests/fabric-load/mods/browser-1.21.1.jar --expect "MODULUS mixin applied|MODULUS item|MODULUS server started"
```

## Firefox

`tests/browser/run-firefox.mjs` drives Firefox through its built-in WebDriver BiDi endpoint and takes the same pages and environment variables as `run-chromium.mjs`:

```
MODULUS_SITE=apps/web/dist MODULUS_FIXTURES=~/.cache/modulus-test-artifacts node tests/browser/run-firefox.mjs harness.html
```

## IDE end to end

```
(cd apps/web && npm run build)
MODULUS_FIXTURES=~/.cache/modulus-test-artifacts node tests/browser/ide-e2e.mjs
```
