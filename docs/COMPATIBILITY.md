# Compatibility

Status as of 2026-12-01. Every entry is classified as verified, partially verified, not implemented, or blocked. "Verified" means a test in this repository exercised it against real artifacts.

## Targets

| Minecraft | Java | Fabric Loader tested | Fabric API tested | Mappings for authors | Runtime namespace | Output remapping |
|---|---|---|---|---|---|---|
| 1.21.1 | 21 | 0.20.1 | 0.116.18+1.21.1 | Mojang official (default), Yarn 1.21.1+build.3 | intermediary | named → intermediary |
| 1.21.11 | 21 | 0.20.1 | 0.141.6+1.21.11 | Mojang official (default), Yarn 1.21.11+build.6 | intermediary | named → intermediary |
| 26.1.2 | 25 | 0.20.1 | 0.155.3+26.1.2 | Mojang names (the game ships unobfuscated) | official (Mojang names) | none |

Versions are not hardcoded in the engine: loader releases come from Fabric Meta, Minecraft metadata from Mojang's version manifest, Fabric API from its POM graph. The table lists what the tests used. Facts behind the namespace column: Fabric Meta reports `net.fabricmc:intermediary:0.0.0` for 26.1.x, Mojang publishes no `client_mappings` for 26.1.2, and Fabric's 26.1 announcement states that the new Loom "does not remap Minecraft or mods".

## Where artifacts come from

| Artifact | Source | Browser access | Integrity |
|---|---|---|---|
| Version manifest, version JSON | `piston-meta.mojang.com` | CORS allowed | version JSON SHA-1 from the manifest |
| Client JAR, client mappings | `piston-data.mojang.com` | CORS allowed | SHA-1 from the version JSON |
| Loader listing | `meta.fabricmc.net` | CORS allowed | HTTPS |
| Loader, its libraries, intermediary, Yarn, Fabric API | `maven.fabricmc.net` | CORS allowed | SHA-256/SHA-1 from Fabric Meta, or the published `.sha1` |
| Minecraft libraries (brigadier, DFU, LWJGL, …) | `libraries.minecraft.net` | **no CORS** | imported by the user from a local Minecraft `libraries` folder or Gradle cache, matched against Mojang's SHA-1 list |

Libraries are matched by content hash, so any folder layout works. Matched files are stored in OPFS and restored on later sessions. Mojang's mapping licence forbids redistributing the mappings, so they are downloaded per user from Mojang and never bundled.

## Results

### Verified

- Mapping parsing and merging of the real 1.21.1 and 1.21.11 intermediary, Mojang and Yarn files: no conflicts, no duplicate names, every intermediary class has a Mojang name.
- Remapping the full 1.21.1 and 1.21.11 client JARs official → named → official with zero differences in names, hierarchy, declarations and references (8,269 and 10,291 classes).
- Fabric API dependency resolution from POMs (0.116.18: 52 artifacts, `pom`-packaged aggregates skipped), no conflicts.
- Development environment assembly for all three targets, natively and in Chromium (WebAssembly).
- Compiling a mod that uses named Minecraft classes, a Fabric API event and a Mixin, for all three targets, with host `javac` and with the in-browser javac.
- Output remapping for 1.21.x: every Minecraft reference in the built JAR is an intermediary name (`javap` inspection), `@Inject(method = "loadLevel")` becomes `method_3735`, inherited members resolve to the declaring class's intermediary name (`DefaultedRegistry.getKey` → `class_7922.method_10221`).
- Independent JAR validation, including a check that no development-only Minecraft class name remains in a 1.21.x JAR.
- Library import: without it, preparation fails and lists each missing library (46 for 1.21.1, 50 for 1.21.11 and 26.1.2); after it, a second preparation with no files succeeds from the OPFS cache.

- **Real Fabric load, 1.21.1** (run by the operator after accepting the EULA, 2026-12-01): the browser-built JAR loaded in a Fabric 0.20.1 dedicated server with Fabric API 0.116.18+1.21.1. The entrypoint ran and used remapped Minecraft APIs (`MODULUS item minecraft:diamond x3 (max 64)`), the Mixin injected into `MinecraftServer.loadLevel` through the rewritten `method_3735` selector, the Fabric API `SERVER_STARTED` callback ran, the server reached `Done` and stopped with exit code 0, and no Mixin or entrypoint errors were logged.
- **Real Fabric load, 1.21.11** (run by the operator, 2026-12-01): the browser-built JAR loaded in Fabric 0.20.1 with Fabric API 0.141.6+1.21.11. All three expectations fired (`MODULUS item minecraft:diamond x3 (max 64)`, the `MinecraftServer.loadLevel` Mixin, the `SERVER_STARTED` callback), the server reached `Done` and exited with code 0, and nothing else was logged at ERROR level. This run used the harness without the flat-world setting.
- **Real Fabric load, 26.1.2** (run by the operator, 2026-12-01, revised sample mod): the browser-built Java 25 JAR, compiled against Mojang names and shipped without remapping, loaded in Fabric 0.20.1 with Fabric API 0.155.3+26.1.2. All four expectations fired (`MODULUS registry lookup minecraft:diamond`, the `MinecraftServer.loadLevel` Mixin, `MODULUS item minecraft:diamond x3 (max 64)`, the `SERVER_STARTED` callback), the server reached `Done` and exited with code 0, nothing was logged at ERROR level. An earlier run with the first sample failed inside the mod: Minecraft 26.1 throws `Components not bound yet` when an `ItemStack` is built during initialization; the JAR itself linked correctly.
- **Real Fabric load, 1.21.1, revised sample** (run by the operator, 2026-12-01): all four expectations fired (`MODULUS registry lookup minecraft:diamond`, the `MinecraftServer.loadLevel` Mixin, `MODULUS item minecraft:diamond x3 (max 64)`, the `SERVER_STARTED` callback), the server reached `Done` and exited with code 0, nothing was logged at ERROR level.
- **Real Fabric load, 1.21.11, revised sample** (run by the operator, 2026-12-01): all four expectations fired, the server reached `Done` and exited with code 0, nothing was logged at ERROR level.

- **Firefox 161** (headless, WebDriver BiDi, 2026-12-01): the compiler suite, the Fabric classpath suite, the engine harness (cross-origin isolated and not, including cancellation) and the Minecraft 1.21.1 environment harness all pass. Environment preparation took 11.4 s, 4.8 s from the OPFS cache, and the build of the sample mod 2.9 s. `performance.measureUserAgentSpecificMemory` is not available in Firefox, so no memory figure was recorded there.
- **IDE end to end in Chromium** (`tests/browser/ide-e2e.mjs`): create, edit, save, select version, import libraries, compile with diagnostics and editor markers, build, validate, download the JAR, retarget to 26.1.2 and build for Java 25, reload and reopen, ZIP export and import, rename and delete.

### Partially verified

- Mixin remapping: `@Mixin` class literals and `@Inject(method = "name")` are load-tested. `@At(target = …)`, `@Accessor`, `@Invoker`, `@Shadow` and `@Unique` are built and checked against Fabric's intermediary file (1.21.1: `tickCount`→`field_4572`, `motd`→`field_4564`, `haveTime`→`method_3866`, `tickChildren`→`method_3813`); not yet load-tested. MixinExtras injectors and `targets = "…"` strings are untested.
- Yarn mappings: merged and checked natively; no mod has been built against Yarn names yet.

### Not implemented

- Mixin selectors with wildcards or regular expressions (reported as build errors, not skipped).
- `@Accessor`/`@Invoker` without an explicit value when the target member is renamed (reported as a build error).
- Refmap generation (not needed for Loom 1.12+ style builds, which this follows).
- Access wideners and class tweakers.
- Minecraft versions other than the three above have not been tested.
- Safari: not tested (no Safari on the test machine). Known risk: Safari's OPFS has historically lacked `createWritable` on the main thread, which the IDE's project storage uses.
- The IDE end-to-end test has not been ported to Firefox.

### Blocked

Nothing is blocked.

## Phase 3 acceptance

All eight criteria are met, with the same sample mod (named Minecraft classes, a Fabric API event and a Mixin) built in Chromium for each target:

| Criterion | 1.21.1 | 1.21.11 | 26.1.2 |
|---|---|---|---|
| Select a Minecraft version | verified | verified | verified |
| Resolve compatible Fabric dependencies | verified | verified | verified |
| Download and validate mappings | verified | verified | not applicable (unobfuscated) |
| Compile Java using named Minecraft classes | verified | verified | verified |
| Produce correctly remapped bytecode | verified (intermediary) | verified (intermediary) | verified (no remap needed) |
| Generate a valid Fabric JAR | verified | verified | verified |
| Pass independent JAR validation | verified | verified | verified |
| Load in a real Fabric environment | verified | verified | verified |
