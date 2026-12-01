package dev.modulus.compiler.wasm;

import org.teavm.jso.JSExport;

public final class CompilerModule {
    private CompilerModule() {
    }

    @JSExport
    public static WasmCompiler createCompiler() {
        return new WasmCompiler();
    }
}
