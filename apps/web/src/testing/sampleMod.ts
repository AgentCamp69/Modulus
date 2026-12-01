import type { ResourceFile, SourceFile } from "../build/protocol";

export function sampleSources(identifier: string): SourceFile[] {
  const mod = `package com.example.modulus;

import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import com.example.modulus.mixin.MinecraftServerAccessor;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.${identifier};
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class ExampleMod implements ModInitializer {
    public static final String MOD_ID = "modulus_example";
    public static final Logger LOGGER = LoggerFactory.getLogger(MOD_ID);

    @Override
    public void onInitialize() {
        ${identifier} id = BuiltInRegistries.ITEM.getKey(Items.DIAMOND);
        LOGGER.info("MODULUS registry lookup {}", id);
        ServerLifecycleEvents.SERVER_STARTED.register(this::onStarted);
    }

    private void onStarted(MinecraftServer server) {
        ItemStack stack = new ItemStack(Items.DIAMOND, 3);
        LOGGER.info("MODULUS item {} x{} (max {})", BuiltInRegistries.ITEM.getKey(stack.getItem()), stack.getCount(), stack.getMaxStackSize());
        LOGGER.info("MODULUS server started: version {}, motd {}, players {}", server.getServerVersion(), server.getMotd(), server.getPlayerCount());
        MinecraftServerAccessor accessor = (MinecraftServerAccessor) server;
        LOGGER.info("MODULUS accessor motd {}, invoker haveTime {}", accessor.modulus$getMotd(), accessor.modulus$haveTime());
    }
}
`;
  const mixin = `package com.example.modulus.mixin;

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
`;
  const accessor = `package com.example.modulus.mixin;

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
`;
  return [
    { path: "com/example/modulus/ExampleMod.java", text: mod },
    { path: "com/example/modulus/mixin/MinecraftServerMixin.java", text: mixin },
    { path: "com/example/modulus/mixin/MinecraftServerAccessor.java", text: accessor },
  ];
}

export function sampleResources(minecraft: string, java: number): ResourceFile[] {
  const encoder = new TextEncoder();
  const metadata = {
    schemaVersion: 1,
    id: "modulus_example",
    version: "1.0.0",
    name: "MODULUS Example",
    environment: "*",
    entrypoints: { main: ["com.example.modulus.ExampleMod"] },
    mixins: ["modulus_example.mixins.json"],
    depends: { fabricloader: ">=0.16.0", "fabric-api": "*", minecraft, java: `>=${java}` },
  };
  const mixins = {
    required: true,
    package: "com.example.modulus.mixin",
    compatibilityLevel: `JAVA_${java}`,
    mixins: ["MinecraftServerMixin", "MinecraftServerAccessor"],
    injectors: { defaultRequire: 1 },
  };
  return [
    { path: "fabric.mod.json", bytes: encoder.encode(JSON.stringify(metadata, null, 2)).buffer },
    { path: "modulus_example.mixins.json", bytes: encoder.encode(JSON.stringify(mixins, null, 2)).buffer },
  ];
}
