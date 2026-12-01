# Compiler research

MODULUS has to turn Java source into JVM bytecode inside a browser tab, with no build server. This document records the candidates evaluated, what was actually tested, and the decision.

Status legend: **verified** means it was run and checked in this repository. **reported** means it is taken from upstream documentation and has not yet been reproduced here.

## Requirements

- Java 21 output (class file major 65) for Minecraft 1.20.5 to 1.21.11.
- Java 25 output (major 69) for Minecraft 26.1 and later.
- Real `javac` semantics and diagnostics, because mod authors test against Gradle + `javac`.
- A classpath of arbitrary JARs (Minecraft, Fabric Loader, Fabric API, libraries).
- Runs in a Web Worker, so it must not depend on the DOM or on blocking the main thread.
- A licence compatible with redistributing the compiled module.

## Candidates

### A. OpenJDK `javac` compiled to WebAssembly GC by TeaVM (selected)

Project: [konsoletyper/teavm-javac](https://github.com/konsoletyper/teavm-javac), Apache-2.0. It builds the `jdk.compiler` sources from `openjdk/jdk25u` into bytecode and compiles that bytecode with [TeaVM](https://teavm.org) 0.17 to a WasmGC module. The upstream module is about 4 MB.

Findings:

- **verified** The upstream build compiles javac from jdk25u, so the same compiler can emit Java 21 and Java 25 class files through `-source`/`-target`. No second toolchain is needed for Java 25.
- **verified** Upstream patches `JavaCompiler.initProcessAnnotations` into a no-op and stubs `AnnotationProxyMaker`. Annotation processors do not run. TeaVM is an ahead-of-time compiler and cannot load arbitrary bytecode at run time, so an annotation processor from a JAR can never execute inside this module. Mixin refmaps must therefore be produced by MODULUS itself (see `BUILD_PIPELINE.md`).
- **verified** Upstream's JavaScript API hard-codes compiler options and its SDK archive is TeaVM's reduced class library, which does not match the real JDK API surface Minecraft code is written against. MODULUS does not use that API. It adds its own entry point (`toolchains/compiler/src/main/java/dev/modulus/compiler`) on top of the same javac build:
  - `CompilerSession` drives `com.sun.tools.javac.main.JavaCompiler` directly with per-build `-source`, `-target`, `-g` and `-parameters`.
  - `ModulusFileManager` serves sources, outputs, a platform archive and any number of classpath archives from memory, indexed by package so large classpaths do not need a linear scan per lookup.
  - `PlatformStubGenerator` reads a real JDK through the `jrt:` filesystem and writes every class of every exported package of the `java.*` modules and `jdk.unsupported`, with code and private members removed, plus a synthetic `java.base` module descriptor that exports all of them. JDK 21: 7,858 classes, 4.5 MB. JDK 25: 7,945 classes, 4.6 MB.
- **verified on the host JVM** `./gradlew hostCheck` runs the MODULUS session on the javac built from jdk25u source, against the generated platform archives. For both releases, a two-file program using sealed interfaces, records, record patterns in `switch` and streams compiles; the class files have major 65 and 69 respectively; the Java 21 output runs on a real JDK 21 and prints the expected result; a broken file produces exactly two errors with file, line, column and offsets, and no output files.
- **verified in Chromium** `modulus-javac.wasm` (2.7 MB, TeaVM 0.17 WasmGC, non-strict mode as upstream uses; strict mode crashes TeaVM's Wasm optimizer on a javac method) runs in a module Web Worker in headless Chromium 158 (`node tests/browser/run-chromium.mjs compiler-poc/`). The same three scenarios pass. The class files the browser produced were written to disk and executed: JDK 21 runs the Java 21 output, JDK 25 runs the Java 25 output, and JDK 21 rejects the Java 25 output with `UnsupportedClassVersionError`. `javap` shows `LineNumberTable`, `SourceFile` and `MethodParameters`, so `-g` and `-parameters` take effect.
- **not yet verified** Firefox and Safari. Firefox no longer speaks the Chrome DevTools Protocol, so the runner needs a WebDriver BiDi path.
- **reported** Upstream runs its compiler tests in a real browser and publishes a live playground at teavm.org.

Risks:

- javac internals change between JDK updates; the submodule is pinned to a single commit and the jdk25u revision is pinned in upstream's `gradle.properties`.
- WasmGC is required: Chromium 119+, Firefox 120+, Safari 18.2+.
- Memory for a full Minecraft classpath is unmeasured. Strategy: pass stub-stripped JARs (method bodies removed) to the compiler, the same way the platform archive is built.

### B. GraalVM Web Image (`native-image --tool:svm-wasm`)

**reported** Oracle publishes a [javac-on-Wasm demo](https://graalvm.github.io/graalvm-demos/web-image/javac) built with GraalVM Web Image. The [documentation](https://www.graalvm.org/dev/reference-manual/web-image/) describes the backend as experimental, requiring Oracle GraalVM 25.1+ and Binaryen 119+.

Not chosen as the primary path because it is labelled experimental, needs Oracle GraalVM (not the OpenJDK distribution installed here) and its licence terms for redistribution were not reviewed. It is the first fallback if TeaVM's output proves too slow or too memory-hungry on a real Minecraft classpath, because it also runs real javac.

### C. CheerpJ

**reported** CheerpJ is a WebAssembly JVM that runs unmodified OpenJDK class libraries in the browser; current documentation lists Java 8, 11 and 17, with newer versions in preview ([overview](https://cheerpj.com/docs/overview)). It could run stock `javac` and even real annotation processors such as the Mixin processor.

Not chosen: it is a proprietary runtime, and its licence terms were not established in this research. Running full `javac` on an interpreted/JIT JVM in the browser is also expected to be heavier than an AOT-compiled javac. It is the only candidate that could run arbitrary annotation processors, so it stays on the list if processor support becomes a hard requirement.

### D. Eclipse Compiler for Java (ECJ) through TeaVM

ECJ (EPL-2.0) has its own name-environment abstraction and no dependency on `javax.tools` file managers, which makes it a natural fit for an in-memory compiler. It would still have to be compiled with TeaVM, its reflection and `ResourceBundle` use would need patching, and its diagnostics differ from what Gradle users see. Not prototyped. It is the fallback if the jdk25u javac build stops working with TeaVM.

### E. Older browser JVMs (Doppio and similar)

Interpreted JVMs written in JavaScript that target Java 8 class libraries and are no longer maintained. They cannot host a javac that understands Java 21. Rejected.

### F. Writing a new Java compiler

Rejected. Matching `javac` on generics inference, pattern matching, records and sealed types is years of work, and any divergence produces mods that compile in MODULUS but not in Gradle, or the reverse.

## Decision

Use OpenJDK javac (jdk25u) compiled by TeaVM to WasmGC, with MODULUS's own session, file manager and JDK platform archives. One compiler module serves both Java 21 and Java 25 targets; the target is selected per build by the platform archive and `-source`/`-target`.

Annotation processing is out of scope for the compiler module. The Mixin refmap is generated by the Rust `mixin-support` crate from the compiled class files and the active mappings.

## Measurements

Headless Chromium 158, Linux x86_64, 16 threads, cross-origin isolated page. Single run, so treat as indicative.

| Measurement | Value |
|---|---|
| `modulus-javac.wasm` | 2,738,078 bytes |
| JDK 21 / JDK 25 platform archive | 4.5 MB / 4.6 MB |
| Module fetch + instantiate | 60 ms |
| Platform archive fetch + index | 136 to 200 ms |
| Two-file program, first compile (Java 21) | 87 ms |
| Same program, repeat compile | 18 to 27 ms |
| Broken file to diagnostics | 10 ms |
| `measureUserAgentSpecificMemory` after all scenarios | 15.8 MB (end of run after collection, not peak) |
| Main-thread heartbeats during the run | 14 at 50 ms intervals, never blocked |

Fabric suite (`compiler-poc/?suite=fabric`, needs `MODULUS_FIXTURES`, see `TESTING.md`), real artifacts from a local Loom cache:

| Scenario | Classpath | Classpath load | Compile |
|---|---|---|---|
| `ModInitializer` entrypoint with slf4j logger | Fabric Loader 0.19.5 + slf4j: 822 classes, 2.0 MB | 49 ms | 46 ms cold, 9 ms warm |
| Same entrypoint | plus Minecraft 1.21.11 merged JAR and `fabric-lifecycle-events-v1`: 11,193 classes, 30.8 MB | 735 ms | 8 ms |
| `@Override onInitialise()` typo | Fabric Loader + slf4j | 48 ms | 9 ms, reports `does.not.override.abstract` and `method.does.not.override.superclass` |

The cached Minecraft JAR uses Mojang's obfuscated names, so this measures classpath scale, not compilation against Minecraft APIs. That needs mapped JARs (Phase 3 and 5). Peak memory during classpath indexing is not measured yet; classpath archives are currently decompressed in full inside the compiler.

Still required: peak memory sampling, compilation against a mapped Minecraft JAR, Firefox and Safari.
