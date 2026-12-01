# Rust migration audit

Audit date: 2026-12-01, at commit `2f3cdaa`.

## Finding: the build engine is already Rust

The request to migrate assumed the repository was "effectively 100% Java". That impression comes from GitHub's language bar. `gh api repos/AgentCamp69/Modulus/languages` returns `{"Java": 6095}`, which is the size of the Java files present around the first pushes. GitHub computes these statistics in the background and the value has not been refreshed since the Rust crates landed. It does not describe the code.

Tracked source, excluding the `third_party/teavm-javac` submodule:

| Language | Files | Lines | Where |
|---|---|---|---|
| Rust | 56 | 6,075 | `crates/*` (11 crates) |
| Java | 13 | 1,013 | `toolchains/compiler` only |
| TypeScript | 8 | 775 | `apps/web/src` |
| JavaScript | 4 | 392 | browser test harness and runner |

Every Java file is part of the compiler backend or its build tooling, which is the role the target architecture assigns to Java. No build-engine subsystem is implemented in Java, so there is nothing to port from Java to Rust. What remains is unfinished Rust work, listed at the end.

## Java: what exists and why it stays

| File(s) | Lines | Responsibility | Decision |
|---|---|---|---|
| `CompilerSession`, `ModulusFileManager`, `FileIndex`, `MemoryFile`, `CompileOptions`, `CompileOutcome`, `DiagnosticRecord` | ~500 | Drives OpenJDK javac's `JavaCompiler` from memory: sources, platform archive, classpath archives, options, diagnostics | Keep. It calls javac internals (`com.sun.tools.javac.*`), so it must be Java compiled together with javac. |
| `wasm/CompilerModule`, `WasmCompiler`, `WasmCompileResult`, `WasmDiagnostic` | ~200 | TeaVM `@JSExport` surface of the compiler module | Keep. It is the WebAssembly boundary of the Java module. |
| `PlatformStubGenerator` | ~170 | Build-time tool: reads a JDK through `jrt:` and writes the JDK 21/25 API archives | Keep for now. It runs at build time on a JDK, never in the browser. Porting it to Rust would be possible (the `classfile` crate can strip classes), but a Rust version would still need the JDK's `jrt` image, which only a JVM reads directly. Low value. |
| `HostCompilerCheck` | ~80 | JVM-side test of the compiler session | Keep as a test. |

## Subsystem inventory

| Subsystem | Current language | Implementation | Intended | Migration needed | Evidence |
|---|---|---|---|---|---|
| Java compilation | Java (javac via TeaVM) | `toolchains/compiler`, `modulus-javac.wasm` | Java | No | Host checks; Chromium suites (`compiler-poc`, `harness.html`) |
| Compiler boundary | Rust + TypeScript | `java-toolchain::JavaCompiler` trait; `browser-bridge::TeaVmJavac` implements it through the `JavacHost` import, which `apps/web/src/workers/javacHost.ts` implements over the TeaVM exports | Rust | No | `harness.html` scenarios in Chromium |
| Class file parsing and writing | Rust | `crates/classfile`: parser, `RawClass` index-preserving model, exact writer, modified UTF-8 codec | Rust | No | 24,693 JDK and Minecraft classes parse and re-serialize byte-identically |
| Bytecode verification of compiler output | Rust | `java-toolchain::verify_output` | Rust | No | unit tests; runs in every browser build |
| ZIP reading and writing | Rust | `crates/archive`: hardened reader (paths, limits, ratios, CRC), deterministic writer | Rust | No | 29,119 real JAR entries read; `unzip -t` and `jar tf` accept output; malicious-archive tests |
| JAR packaging | Rust | `crates/jar-builder` | Rust | No | tests in `build-validator/tests/jar.rs`; reproducible JARs from the browser |
| Fabric metadata | Rust | `crates/fabric-metadata`: `fabric.mod.json` parse, generate, reference checks | Rust | No | 47 real Fabric mods validate cleanly |
| JAR validation | Rust | `crates/build-validator` | Rust | No | 7 tests; runs in every browser build |
| Build orchestration, progress, cancellation | Rust | `crates/core::run_build`, `BuildMonitor` | Rust | No | host-javac integration tests; Chromium harness incl. cancellation |
| Worker coordination | TypeScript | `BuildClient`, `build.worker.ts` | TypeScript | No | Chromium harness, isolated and non-isolated |
| Maven resolution, POM parsing, checksums | Rust | `crates/resolver` (sans-IO) | Rust | No | unit tests; real Fabric API 0.116.18+1.21.1 graph (52 artifacts) |
| Mappings (Tiny v2, ProGuard, merge) | Rust | `crates/mappings` | Rust | No | real 1.21.1 and 1.21.11 intermediary, Yarn and Mojang mappings merge with no conflicts |
| Bytecode remapping | Rust | `crates/remapper` | Rust | No | full 1.21.1 and 1.21.11 client JARs round-trip official → named → official with zero differences |
| Mojang version metadata, Fabric Meta | not implemented | | Rust | Write in Rust | |
| Development environment assembly (remapped Minecraft and Fabric API classpath) | not implemented | | Rust | Write in Rust | |
| Output remapping stage (named → intermediary) | not implemented | | Rust | Write in Rust | |
| Mixin annotation remapping and refmaps | not implemented | `StringValueHook` extension point exists in `remapper` | Rust | Write in Rust | |
| Build caching | not implemented | | Rust (cache keys and invalidation), TypeScript (OPFS storage) | Write | |
| Project analysis (Modulus TOML, Gradle import analysis) | not implemented | | Rust | Write in Rust | |
| Persistent storage, UI, Monaco | not implemented | | TypeScript | Write | |

## Interoperability boundary

Decision: two WebAssembly modules in one dedicated worker, Rust calling Java through a JavaScript host object.

- `modulus_engine` (Rust, wasm-bindgen, linear memory) owns the build. When it needs compilation it calls the `JavacHost` interface, a typed TypeScript object.
- `modulus-javac` (Java, TeaVM, WasmGC) is loaded by the same worker. `JavacHost` forwards calls to its exports.
- Why not one module: TeaVM emits WasmGC and Rust emits linear-memory Wasm. There is no toolchain that links them into one module.
- Why not separate workers: compilation is the one step that needs the engine's data (sources, classpath ids), so a second worker would add a full copy of every classpath archive and a message round trip per build. Keeping both modules in one worker lets the engine call javac synchronously between its stages.
- Measured cost: classpath archives are copied once into the engine and once into javac's index. For a full Minecraft classpath this doubles memory, so archives will be reduced to API stubs (`remapper::strip_to_api`) before they reach javac.
- Verified: `harness.html` in Chromium runs builds, compile errors, validation failures and cancellation through this boundary.

## Remaining work, in order

1. Mojang version JSON and Fabric Meta parsing in `resolver`.
2. Development environment assembly in Rust: select mappings, remap Minecraft and Fabric API to the named namespace as API stubs, build the classpath.
3. Output remap stage in `core` (named → intermediary for 1.21.x, skipped for 26.1+), plus a validator check for leftover named Minecraft references.
4. Mixin annotation remapping through `StringValueHook`.
5. Real Fabric load test.
6. Build caching, project analysis, storage and UI.

None of these replace Java code. Each lands with tests before the pipeline uses it.
