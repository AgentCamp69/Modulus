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
| `classfile` | implemented, tested on 24,693 classes from JDK 25 and Minecraft 1.21.11 | Class file parsing, constant pool, attributes, annotation types, version checks |
| `java-toolchain` | implemented | Compiler trait, request/response types, output verification |
| `virtual-fs`, `project`, `resolver`, `mappings`, `remapper`, `mixin`, `jar`, `validator`, `core`, `browser-bridge` | not started | See `BUILD_PIPELINE.md` once written |

Crates are added when they have working code, not as empty placeholders.

## Toolchains

`toolchains/compiler` builds the compiler backend and the JDK platform archives:

- `src/main/java/dev/modulus/compiler`: in-memory javac session and file manager. It runs on the host JVM for tests and is compiled to WasmGC for the browser.
- `src/main/java/dev/modulus/compiler/wasm`: the JavaScript-facing exports.
- `src/platformTool`: generates `jdk21-platform.zip` and `jdk25-platform.zip` from installed JDKs.
- `third_party/teavm-javac` (git submodule, pinned): builds javac from openjdk/jdk25u and provides the TeaVM patches javac needs.
