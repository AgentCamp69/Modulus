# Build pipeline

This describes what the engine does today. Stages not listed here are not implemented.

## Stages

| Stage | Owner | What happens | Fails when |
|---|---|---|---|
| `prepare` | `core` | Checks the compiler supports the Java release, sources exist, source paths are relative `.java` paths without `..`, classpath ids are unique | any check fails (`InvalidRequest`) |
| `compile` | `JavaCompiler` backend | javac compiles all sources against the platform archive and the classpath | backend error, or javac reports errors |
| `verify-bytecode` | `java-toolchain` | Every output parses as a class file, has the target major version, does not use preview features, and its declared name matches its path | any problem |
| `remap` | `remapper` | For 1.21.x, rewrites every class from the named namespace to intermediary using the environment's mapping and hierarchy plus the mod's own classes; Mixin annotations are rewritten in place (Loom 1.12+ behaviour, no refmap). The result is verified again. A no-op for 26.1+ and for builds without an environment. | a member cannot be remapped, a Mixin selector is ambiguous or uses unsupported syntax |
| `package` | `jar-builder` | Writes `META-INF/`, the generated manifest, `fabric.mod.json`, directory entries, then resources and classes in sorted order with fixed timestamps | reserved paths (`MANIFEST.MF`, signature files), unsafe paths, duplicates, missing `fabric.mod.json` |
| `validate` | `build-validator` | Re-reads the finished JAR from bytes: ZIP integrity, manifest, `fabric.mod.json` schema, entrypoint/mixin/access widener/icon references, entrypoint interface types, class versions, mod id, and for 1.21.x any reachable reference to a development-only Minecraft class name | any error finding |

A build only reports success after `validate` passes, and only then is a JAR returned. Builds are reproducible: identical inputs give byte-identical JARs (verified in Chromium across a worker restart).

## Development environment

Before building against Minecraft, the worker prepares an environment (`crates/environment`, driven by `apps/web/src/workers/environment.ts`):

1. Fetch Mojang's version manifest and the version JSON (SHA-1 checked), and Fabric Meta's loader listing.
2. Restore Minecraft libraries from OPFS, then match user-imported files by SHA-1. Missing libraries stop the process with a list of coordinates, paths and hashes.
3. Resolve Fabric API through its POM graph.
4. Download the client JAR, Mojang mappings, intermediary, the loader and its libraries, and every Fabric API module, using OPFS first. Rust verifies every checksum.
5. Build the mapping tree, remap Minecraft (official → named) and Fabric API (intermediary → named) into API stubs, and record the named → intermediary remapping for the `remap` stage.

## Not yet in the pipeline

- Access wideners and class tweakers.
- Loading the JAR in a real Fabric environment has been prepared but not run (see `COMPATIBILITY.md`, Blocked).
