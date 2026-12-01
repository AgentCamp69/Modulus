# Testing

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
