# Build pipeline

This describes what the engine does today. Stages not listed here are not implemented.

## Stages

| Stage | Owner | What happens | Fails when |
|---|---|---|---|
| `prepare` | `core` | Checks the compiler supports the Java release, sources exist, source paths are relative `.java` paths without `..`, classpath ids are unique | any check fails (`InvalidRequest`) |
| `compile` | `JavaCompiler` backend | javac compiles all sources against the platform archive and the classpath | backend error, or javac reports errors |
| `verify-bytecode` | `java-toolchain` | Every output parses as a class file, has the target major version, does not use preview features, and its declared name matches its path | any problem |
| `package` | `jar-builder` | Writes `META-INF/`, the generated manifest, `fabric.mod.json`, directory entries, then resources and classes in sorted order with fixed timestamps | reserved paths (`MANIFEST.MF`, signature files), unsafe paths, duplicates, missing `fabric.mod.json` |
| `validate` | `build-validator` | Re-reads the finished JAR from bytes: ZIP integrity, manifest, `fabric.mod.json` schema, entrypoint/mixin/access widener/icon references, entrypoint interface types, class versions, mod id | any error finding |

A build only reports success after `validate` passes, and only then is a JAR returned. Builds are reproducible: identical inputs give byte-identical JARs (verified in Chromium across a worker restart).

## Not yet in the pipeline

- Dependency resolution: classpath archives are supplied by the caller.
- Minecraft artifacts, mappings and remapping: needed before a mod can reference Minecraft classes. Until then the pipeline is correct only for code that compiles against Fabric Loader and libraries.
- Mixin refmap generation: mixin configs are validated, but no refmap is produced. A mixin config that names a refmap fails validation unless the refmap is supplied as a resource.
- Annotation processing: not supported by the compiler backend.
- Loading the JAR in a real Fabric environment has not been tested yet.
