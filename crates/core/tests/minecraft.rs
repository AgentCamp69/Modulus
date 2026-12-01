mod support;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use modulus_archive::{ArchiveReader, ReadLimits};
use modulus_classfile::ClassFile;
use modulus_core::{BuildRequest, Resource, SilentMonitor, run_build};
use modulus_environment::{AssemblyMonitor, EnvironmentInputs, LibraryStore, NamedMappings, VerifiedInput, assemble};
use modulus_java_toolchain::{JavaRelease, SourceUnit};
use modulus_resolver::{
    Checksum, Coordinate, FABRIC_MAVEN, MavenResolver, Progress, Repository, parse_loader_versions, parse_version,
};
use support::host_javac::HostJavac;

fn artifacts() -> PathBuf {
    PathBuf::from(std::env::var("MODULUS_MAPPING_ARTIFACTS").unwrap_or_default())
}

fn cached_fetch(url: &str) -> Option<Vec<u8>> {
    let cache = artifacts().join("http-cache").join(url.trim_start_matches("https://"));
    if let Ok(bytes) = std::fs::read(&cache) {
        return Some(bytes);
    }
    let output = Command::new("curl").args(["-sf", "--max-time", "120", url]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    std::fs::create_dir_all(cache.parent()?).ok()?;
    std::fs::write(&cache, &output.stdout).ok()?;
    Some(output.stdout)
}

fn maven_input(coordinate: &Coordinate) -> VerifiedInput {
    let url = format!("{FABRIC_MAVEN}/{}", coordinate.path());
    let bytes = cached_fetch(&url).unwrap_or_else(|| panic!("download failed: {url}"));
    let sha1 = cached_fetch(&format!("{url}.sha1")).unwrap_or_else(|| panic!("no checksum for {url}"));
    let checksum = Checksum::from_checksum_file(&String::from_utf8_lossy(&sha1), 40).unwrap_or_else(|e| panic!("{e}"));
    VerifiedInput { coordinate: coordinate.clone(), checksum, bytes: Arc::from(bytes) }
}

fn fabric_api(root: &str) -> Vec<VerifiedInput> {
    let repository = Repository::new("fabric", FABRIC_MAVEN).unwrap_or_else(|e| panic!("{e}"));
    let mut resolver = MavenResolver::new(vec![repository]);
    let root = Coordinate::parse(root).unwrap_or_else(|e| panic!("{e}"));
    let resolution = loop {
        match resolver.resolve(std::slice::from_ref(&root)).unwrap_or_else(|e| panic!("{e}")) {
            Progress::Resolved(resolution) => break resolution,
            Progress::NeedPoms(requests) => {
                for request in requests {
                    let body = request.urls.iter().find_map(|url| cached_fetch(url));
                    resolver.provide_pom(&request.coordinate, body.as_deref()).unwrap_or_else(|e| panic!("{e}"));
                }
            }
        }
    };
    assert!(resolution.conflicts.is_empty(), "{:?}", resolution.conflicts);
    resolution.artifacts.iter().filter(|a| a.packaging != "pom" && a.coordinate.artifact != "fabric-api").map(|a| maven_input(&a.coordinate)).collect()
}

fn import_libraries(directory: &Path, store: &mut LibraryStore, wanted: &std::collections::HashMap<String, &modulus_resolver::Library>) {
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            import_libraries(&path, store, wanted);
        } else if path.extension().is_some_and(|extension| extension == "jar") {
            store.offer(std::fs::read(&path).unwrap_or_default(), wanted);
        }
    }
}

struct Steps(Vec<String>);

impl AssemblyMonitor for Steps {
    fn step(&mut self, label: &str) {
        self.0.push(label.to_owned());
    }

    fn is_cancelled(&self) -> bool {
        false
    }
}

fn example_mod(identifier: &str) -> String {
    format!(
        r#"package com.example.modulus;

import com.example.modulus.mixin.MinecraftServerAccessor;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.{identifier};
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class ExampleMod implements ModInitializer {{
    public static final String MOD_ID = "modulus_example";
    public static final Logger LOGGER = LoggerFactory.getLogger(MOD_ID);

    @Override
    public void onInitialize() {{
        {identifier} id = BuiltInRegistries.ITEM.getKey(Items.DIAMOND);
        LOGGER.info("MODULUS registry lookup {{}}", id);
        ServerLifecycleEvents.SERVER_STARTED.register(this::onStarted);
    }}

    private void onStarted(MinecraftServer server) {{
        ItemStack stack = new ItemStack(Items.DIAMOND, 3);
        LOGGER.info("MODULUS item {{}} x{{}} (max {{}})", BuiltInRegistries.ITEM.getKey(stack.getItem()), stack.getCount(), stack.getMaxStackSize());
        LOGGER.info("MODULUS server started: version {{}}, motd {{}}, players {{}}", server.getServerVersion(), server.getMotd(), server.getPlayerCount());
        MinecraftServerAccessor accessor = (MinecraftServerAccessor) server;
        LOGGER.info("MODULUS accessor motd {{}}, invoker haveTime {{}}", accessor.modulus$getMotd(), accessor.modulus$haveTime());
    }}
}}
"#
    )
}

const MIXIN: &str = r#"package com.example.modulus.mixin;

import com.example.modulus.ExampleMod;
import java.util.function.BooleanSupplier;
import net.minecraft.server.MinecraftServer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(MinecraftServer.class)
public abstract class MinecraftServerMixin {
    @Shadow
    private int tickCount;

    @Unique
    private boolean modulus$reportedTick;

    @Inject(method = "loadLevel", at = @At("HEAD"))
    private void modulus$beforeLoadLevel(CallbackInfo info) {
        ExampleMod.LOGGER.info("MODULUS mixin applied: MinecraftServer.loadLevel");
    }

    @Inject(method = "tickServer", at = @At(value = "INVOKE", target = "Lnet/minecraft/server/MinecraftServer;tickChildren(Ljava/util/function/BooleanSupplier;)V"))
    private void modulus$beforeTickChildren(BooleanSupplier hasTimeLeft, CallbackInfo info) {
        if (!modulus$reportedTick) {
            modulus$reportedTick = true;
            ExampleMod.LOGGER.info("MODULUS at-target tickChildren reached, shadow tickCount {}", tickCount);
        }
    }
}
"#;

const ACCESSOR: &str = r#"package com.example.modulus.mixin;

import net.minecraft.server.MinecraftServer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Accessor;
import org.spongepowered.asm.mixin.gen.Invoker;

@Mixin(MinecraftServer.class)
public interface MinecraftServerAccessor {
    @Accessor("motd")
    String modulus$getMotd();

    @Invoker("haveTime")
    boolean modulus$haveTime();
}
"#;

fn resources(java: u16, minecraft: &str) -> Vec<Resource> {
    let metadata = format!(
        r#"{{"schemaVersion": 1, "id": "modulus_example", "version": "1.0.0", "name": "MODULUS Example", "environment": "*",
"entrypoints": {{"main": ["com.example.modulus.ExampleMod"]}}, "mixins": ["modulus_example.mixins.json"],
"depends": {{"fabricloader": ">=0.16.0", "fabric-api": "*", "minecraft": "{minecraft}", "java": ">={java}"}}}}"#
    );
    let mixins = format!(
        r#"{{"required": true, "package": "com.example.modulus.mixin", "compatibilityLevel": "JAVA_{java}", "mixins": ["MinecraftServerMixin", "MinecraftServerAccessor"], "injectors": {{"defaultRequire": 1}}}}"#
    );
    vec![
        Resource { path: "fabric.mod.json".into(), bytes: metadata.into_bytes() },
        Resource { path: "modulus_example.mixins.json".into(), bytes: mixins.into_bytes() },
    ]
}

fn build_for(minecraft: &str, fabric_api_version: &str, mappings: NamedMappings, identifier: &str) {
    let started = std::time::Instant::now();
    let version = parse_version(&std::fs::read(artifacts().join(minecraft).join("version.json")).unwrap_or_default())
        .unwrap_or_else(|e| panic!("{e}"));
    let loaders = parse_loader_versions(&std::fs::read(artifacts().join(minecraft).join("fabric-loaders.json")).unwrap_or_default())
        .unwrap_or_else(|e| panic!("{e}"));
    let loader = loaders.iter().find(|release| release.stable).unwrap_or_else(|| panic!("no stable loader"));
    let mut store = LibraryStore::new();
    let wanted = LibraryStore::wanted(&version);
    import_libraries(&artifacts().join("minecraft-libraries"), &mut store, &wanted);
    let loader_libraries = loader
        .libraries
        .iter()
        .map(|library| {
            let bytes = cached_fetch(&library.url).unwrap_or_else(|| panic!("download failed: {}", library.url));
            let checksum = library.checksum.clone().unwrap_or_else(|| panic!("{} has no checksum", library.coordinate));
            VerifiedInput { coordinate: library.coordinate.clone(), checksum, bytes: Arc::from(bytes) }
        })
        .collect();
    let mut intermediary_coordinate = loader.intermediary.clone();
    intermediary_coordinate.classifier = Some("v2".into());
    let yarn = match &mappings {
        NamedMappings::Yarn { version } => {
            Some(maven_input(&Coordinate::parse(&format!("net.fabricmc:yarn:{version}:v2")).unwrap_or_else(|e| panic!("{e}"))))
        }
        NamedMappings::Mojang => None,
    };
    let inputs = EnvironmentInputs {
        version: &version,
        loader,
        mappings,
        client_jar: Arc::from(std::fs::read(artifacts().join(minecraft).join("client.jar")).unwrap_or_default()),
        client_mappings: std::fs::read(artifacts().join(minecraft).join("client_mappings.txt")).ok().map(Arc::from),
        intermediary: loader.has_intermediary().then(|| maven_input(&intermediary_coordinate)),
        yarn,
        loader_jar: maven_input(&loader.loader),
        loader_libraries,
        fabric_api: fabric_api(&format!("net.fabricmc.fabric-api:fabric-api:{fabric_api_version}")),
        libraries: &store,
    };
    let mut steps = Steps(Vec::new());
    let environment = assemble(inputs, &mut steps).unwrap_or_else(|e| panic!("{e}"));
    let assembled = started.elapsed();
    let report = &environment.report;
    println!(
        "{minecraft}: environment in {} ms; java {}, loader {}, {} Fabric API modules, mappings: {}; runtime {}; {} libraries; {} Minecraft classes; classpath {} MB",
        assembled.as_millis(),
        report.java_release,
        report.loader,
        report.fabric_api.len(),
        report.mappings,
        report.runtime_namespace,
        report.libraries,
        report.minecraft_classes,
        report.classpath_bytes / 1_000_000
    );

    let release = JavaRelease::from_number(report.java_release).unwrap_or_else(|| panic!("java {}", report.java_release));
    let request = BuildRequest {
        mod_id: "modulus_example".into(),
        release,
        sources: vec![
            SourceUnit { path: "com/example/modulus/ExampleMod.java".into(), text: example_mod(identifier) },
            SourceUnit { path: "com/example/modulus/mixin/MinecraftServerMixin.java".into(), text: MIXIN.into() },
            SourceUnit { path: "com/example/modulus/mixin/MinecraftServerAccessor.java".into(), text: ACCESSOR.into() },
        ],
        resources: resources(report.java_release, minecraft),
        class_path: environment.class_path.clone(),
        manifest_attributes: vec![("Fabric-Minecraft-Version".into(), minecraft.into())],
        debug_info: true,
        parameter_names: true,
        output_mapping: environment.output.clone(),
    };
    let mut compiler = HostJavac::locate(&format!("mc-{minecraft}"));
    let artifact = run_build(&mut compiler, &request, &mut SilentMonitor).unwrap_or_else(|failure| panic!("{failure}: {failure:?}"));
    println!("{minecraft}: built {} bytes in {} ms total; validation findings: {:?}", artifact.jar.len(), started.elapsed().as_millis(), artifact.validation.findings);

    let reader = ArchiveReader::new(&artifact.jar, ReadLimits::UNTRUSTED_PROJECT).unwrap_or_else(|e| panic!("{e}"));
    let read = |path: &str| reader.find(path).map(|e| reader.read(e)).and_then(Result::ok).unwrap_or_else(|| panic!("{path} missing"));
    let main = ClassFile::parse(&read("com/example/modulus/ExampleMod.class")).unwrap_or_else(|e| panic!("{e}"));
    let referenced: Vec<&str> = main.constant_pool.referenced_classes().filter(|name| name.starts_with("net/minecraft/")).collect();
    println!("{minecraft}: Minecraft classes referenced at runtime: {referenced:?}");
    let mixin_bytes = read("com/example/modulus/mixin/MinecraftServerMixin.class");
    let mixin = ClassFile::parse(&mixin_bytes).unwrap_or_else(|e| panic!("{e}"));
    let strings: Vec<&str> = mixin
        .constant_pool
        .entries()
        .filter_map(|(_, constant)| match constant {
            modulus_classfile::Constant::Utf8(text) if text.starts_with("method_") || text == "loadLevel" => Some(text.as_str()),
            _ => None,
        })
        .collect();
    println!("{minecraft}: mixin selector strings in the output: {strings:?}");
    let accessor = ClassFile::parse(&read("com/example/modulus/mixin/MinecraftServerAccessor.class")).unwrap_or_else(|e| panic!("{e}"));
    let accessor_strings: Vec<&str> = accessor
        .constant_pool
        .entries()
        .filter_map(|(_, constant)| match constant {
            modulus_classfile::Constant::Utf8(text) if text.starts_with("field_") || text.starts_with("method_") => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let at_targets: Vec<&str> = mixin
        .constant_pool
        .entries()
        .filter_map(|(_, constant)| match constant {
            modulus_classfile::Constant::Utf8(text) if text.starts_with("Lnet/minecraft/server/MinecraftServer;") => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let shadow_fields: Vec<String> = mixin.fields.iter().map(|field| format!("{} {}", field.name, field.descriptor)).collect();
    println!("{minecraft}: accessor/invoker values {accessor_strings:?}; @At targets {at_targets:?}; mixin fields {shadow_fields:?}");
    if environment.output.is_some() {
        assert_eq!(accessor_strings.len(), 2, "accessor and invoker values should be remapped");
        assert!(at_targets.iter().any(|target| target.contains(";method_") && target.ends_with("(Ljava/util/function/BooleanSupplier;)V")));
        assert!(mixin.fields.iter().any(|field| field.name.starts_with("field_") && field.descriptor == "I"));
    }
    let output = artifacts().join("built-mods");
    std::fs::create_dir_all(&output).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(output.join(format!("modulus-example-{minecraft}.jar")), &artifact.jar).unwrap_or_else(|e| panic!("{e}"));
    build_template(minecraft, release, &environment, fabric_api_version);
    if environment.output.is_some() {
        let obfuscated_members: Vec<String> = [&main, &mixin]
            .iter()
            .flat_map(|class| {
                let pool = &class.constant_pool;
                pool.entries().filter_map(move |(_, constant)| {
                    let (owner, name_and_type) = match constant {
                        modulus_classfile::Constant::FieldRef { class, name_and_type }
                        | modulus_classfile::Constant::MethodRef { class, name_and_type }
                        | modulus_classfile::Constant::InterfaceMethodRef { class, name_and_type } => (*class, *name_and_type),
                        _ => return None,
                    };
                    let owner = pool.class_name(owner).ok()?;
                    let modulus_classfile::Constant::NameAndType { name, .. } = pool.get(name_and_type).ok()? else { return None };
                    let name = pool.utf8(*name).ok()?;
                    let suspicious = owner.starts_with("net/minecraft/") && name.len() <= 3 && name.chars().all(|c| c.is_ascii_lowercase() || c == '_');
                    suspicious.then(|| format!("{owner}.{name}"))
                })
            })
            .collect();
        assert!(obfuscated_members.is_empty(), "obfuscated member names leaked into the output: {obfuscated_members:?}");
        assert!(referenced.iter().all(|name| name.starts_with("net/minecraft/class_") || name.starts_with("net/minecraft/server/MinecraftServer")));
    } else {
        assert!(referenced.contains(&"net/minecraft/world/item/ItemStack"));
    }
}

fn build_template(minecraft: &str, release: JavaRelease, environment: &modulus_environment::DevelopmentEnvironment, fabric_api: &str) {
    use modulus_project::{FabricSection, LayoutSection, MinecraftSection, ProjectConfig, ProjectSection, analyze, create_template};
    let config = ProjectConfig {
        project: ProjectSection { name: "Template Check".into(), mod_id: "template_check".into(), version: "1.0.0".into(), package: "dev.modulus.template".into() },
        minecraft: MinecraftSection { version: minecraft.into(), java: release.number(), yarn: None },
        fabric: FabricSection { loader: "0.20.1".into(), api: fabric_api.into() },
        layout: LayoutSection::default(),
    };
    let layout = analyze(&create_template(&config).unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
    let request = BuildRequest {
        mod_id: layout.config.project.mod_id.clone(),
        release,
        sources: layout.sources.iter().map(|s| SourceUnit { path: s.path.clone(), text: s.text.clone() }).collect(),
        resources: layout.resources.iter().map(|r| Resource { path: r.path.clone(), bytes: r.bytes.clone() }).collect(),
        class_path: environment.class_path.clone(),
        manifest_attributes: Vec::new(),
        debug_info: true,
        parameter_names: true,
        output_mapping: environment.output.clone(),
    };
    let mut compiler = HostJavac::locate(&format!("template-{minecraft}"));
    let artifact = run_build(&mut compiler, &request, &mut SilentMonitor).unwrap_or_else(|failure| panic!("template: {failure}: {failure:?}"));
    println!("{minecraft}: generated template built ({} bytes, classes {:?})", artifact.jar.len(), artifact.classes);
}

#[test]
#[ignore = "needs MODULUS_MAPPING_ARTIFACTS, network access for Fabric Maven, and a host javac"]
fn builds_mod_for_minecraft_1_21_1_with_mojang_names() {
    build_for("1.21.1", "0.116.18+1.21.1", NamedMappings::Mojang, "ResourceLocation");
}

#[test]
#[ignore = "needs MODULUS_MAPPING_ARTIFACTS, network access for Fabric Maven, and a host javac"]
fn builds_mod_for_minecraft_1_21_11_with_mojang_names() {
    build_for("1.21.11", "0.141.6+1.21.11", NamedMappings::Mojang, "Identifier");
}

#[test]
#[ignore = "needs MODULUS_MAPPING_ARTIFACTS, network access for Fabric Maven, and a host javac"]
fn builds_mod_for_minecraft_26_1_2_unobfuscated() {
    build_for("26.1.2", "0.155.3+26.1.2", NamedMappings::Mojang, "Identifier");
}
