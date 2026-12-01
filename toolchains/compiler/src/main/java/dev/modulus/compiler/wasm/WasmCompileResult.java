package dev.modulus.compiler.wasm;

import org.teavm.jso.JSExport;
import org.teavm.jso.JSProperty;

public final class WasmCompileResult {
    private final boolean successful;
    private final WasmDiagnostic[] diagnostics;
    private final String[] outputPaths;

    WasmCompileResult(boolean successful, WasmDiagnostic[] diagnostics, String[] outputPaths) {
        this.successful = successful;
        this.diagnostics = diagnostics;
        this.outputPaths = outputPaths;
    }

    @JSExport
    @JSProperty
    public boolean isSuccessful() {
        return successful;
    }

    @JSExport
    @JSProperty
    public WasmDiagnostic[] getDiagnostics() {
        return diagnostics;
    }

    @JSExport
    @JSProperty
    public String[] getOutputPaths() {
        return outputPaths;
    }
}
