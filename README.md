# MODULUS

A browser-native environment for building Minecraft Fabric mods. Compilation, dependency resolution, bytecode processing and JAR packaging run inside the browser, with no build server.

Status: the build engine works end to end in Chromium. A Fabric mod written against named Minecraft classes compiles in the browser, is remapped to the runtime namespace, packaged, validated, and loads in a real Fabric server for Minecraft 1.21.1, 1.21.11 and 26.1.2. There is no editor UI yet. See `docs/COMPATIBILITY.md` for exactly what is verified.
