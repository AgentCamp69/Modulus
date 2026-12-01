# Architecture

MODULUS is Rust-first. The build engine (orchestration, project analysis, dependency resolution, class file processing, mappings, remapping, Fabric metadata, Mixin processing, JAR creation, caching, diagnostics and validation) is written in Rust and runs in the browser as WebAssembly inside Web Workers.

TypeScript owns the user interface, the Monaco editor, worker coordination and browser APIs (IndexedDB, OPFS, `fetch`, file pickers).

The Java compiler is a separate backend behind a Rust trait. Nothing else in the engine depends on which compiler is in use.

```
 main thread (TypeScript + React)
   UI, editor, project browser, settings
        │ typed messages (postMessage, transferable buffers)
        ▼
 build worker
   modulus engine (Rust → wasm32, wasm-bindgen)
     project · resolver · classfile · mappings · remapper · mixin · jar · validator
        │ JavaCompiler trait
        ▼
   compiler backend: modulus-javac.wasm (OpenJDK javac, TeaVM → WasmGC)
```

## Compiler boundary

`crates/java-toolchain` defines the contract:

- `JavaCompiler` with `name`, `supports(JavaRelease)` and `compile(&CompileRequest) -> Result<CompileOutput, CompilerError>`.
- `CompileRequest` carries the release, source units, classpath archives (each with a stable id so a backend can keep its index between builds), and debug/parameter flags.
- `CompileOutput` carries success, structured diagnostics and produced files.
- `verify_output` checks every produced class file with `crates/classfile` (parseable, expected major version, no preview dependency, name matches path, no duplicates, no success reported alongside errors). The engine runs this for every backend, so a backend cannot report a build as successful while handing back bad bytecode.

The first backend is OpenJDK javac compiled by TeaVM (see `COMPILER_RESEARCH.md`). WasmGC modules produced by TeaVM are instantiated by JavaScript, so the Rust side reaches it through a small imported interface in the browser bridge crate. Replacing the backend (GraalVM Web Image, ECJ, or a future Rust Java compiler) means implementing the trait, not touching the rest of the engine.

## Crates

| Crate | State | Responsibility |
|---|---|---|
| `classfile` | implemented; parses 24,693 classes from JDK 25 and Minecraft 1.21.11 | Class file parsing, constant pool, attributes, annotation types, version checks |
| `java-toolchain` | implemented | `JavaCompiler` trait, request/response types, output verification |
| `archive` | implemented; reads all 29,119 entries of real Minecraft and Fabric JARs | Hardened ZIP reader (path, size, ratio, entry limits, CRC checks) and deterministic writer |
| `fabric-metadata` | implemented; validates 47 real Fabric API and Loader `fabric.mod.json` files | `fabric.mod.json` schema 1 parsing, generation, reference checks against JAR contents |
| `jar-builder` | implemented | Mod JAR layout, generated manifest, reserved-path and conflict rules |
| `build-validator` | implemented | Independent validation of a finished JAR: structure, manifest, metadata, entrypoint types, class versions |
| `core` | implemented; integration-tested with a host `javac` backend | Staged build orchestration, progress, cooperative cancellation, structured failures |
| `browser-bridge` | implemented; tested in Chromium | wasm-bindgen engine, `TeaVmJavac` backend over the `JavacHost` import |
| `mappings` | implemented; merges real 1.21.1 and 1.21.11 intermediary, Yarn and Mojang mappings | Tiny v2 and ProGuard parsing, multi-namespace tree, merging, descriptor and signature remapping |
| `remapper` | implemented; full client JARs round-trip official → named → official exactly | Structural class and JAR remapping with hierarchy-aware members, lambdas, attributes, annotations, API stubs |
| `resolver` | implemented; resolves the real Fabric API graph | Sans-IO Maven resolution, POM inheritance, conflict reporting, SHA-1/SHA-256 checks |
| mixin support, project parser, build cache, development environment | not started | see `RUST_MIGRATION.md` |

Crates are added when they have working code, not as empty placeholders.

## Browser runtime

```
main thread                      build worker (module worker)
BuildClient ── postMessage ───▶  build.worker.ts
  cancel(): Atomics flag            Engine (Rust, wasm-bindgen, 570 KB)
  or terminate + respawn              run_build → TeaVmJavac ──▶ JavacHost (TypeScript)
                                                                   └▶ modulus-javac.wasm (TeaVM WasmGC)
```

- Messages are typed by `apps/web/src/build/protocol.ts`. The engine returns a JSON summary that `summary.ts` validates field by field before the UI sees it.
- Classpath archives and resources cross the worker boundary as transferred `ArrayBuffer`s.
- Cancellation: on cross-origin isolated pages the client writes the build id into a `SharedArrayBuffer`; the engine checks it between stages. A stage that does not finish within 1.5 s, or any cancel on a non-isolated page, terminates the worker. The client then respawns it and re-sends the classpath. javac itself cannot be interrupted mid-compile except by termination.
- Known cost: each classpath archive is held once in the engine and once (decompressed) inside the compiler. Stripping method bodies before handing archives to javac is planned.

## Toolchains

`toolchains/compiler` builds the compiler backend and the JDK platform archives:

- `src/main/java/dev/modulus/compiler`: in-memory javac session and file manager. It runs on the host JVM for tests and is compiled to WasmGC for the browser.
- `src/main/java/dev/modulus/compiler/wasm`: the JavaScript-facing exports.
- `src/platformTool`: generates `jdk21-platform.zip` and `jdk25-platform.zip` from installed JDKs.
- `third_party/teavm-javac` (git submodule, pinned): builds javac from openjdk/jdk25u and provides the TeaVM patches javac needs.
