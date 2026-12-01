package dev.modulus.compiler.wasm;

import dev.modulus.compiler.CompileOptions;
import dev.modulus.compiler.CompileOutcome;
import dev.modulus.compiler.CompilerSession;
import dev.modulus.compiler.DiagnosticRecord;
import java.io.IOException;
import org.teavm.jso.JSExport;
import org.teavm.jso.typedarrays.Int8Array;

public final class WasmCompiler {
    private final CompilerSession session = new CompilerSession();

    WasmCompiler() {
    }

    @JSExport
    public void setPlatform(Int8Array archive) throws IOException {
        session.setPlatform(archive.copyToJavaArray());
    }

    @JSExport
    public int addClassPathArchive(String id, Int8Array archive) throws IOException {
        return session.addClassPathArchive(id, archive.copyToJavaArray());
    }

    @JSExport
    public void removeClassPathArchive(String id) {
        session.removeClassPathArchive(id);
    }

    @JSExport
    public void clearClassPath() {
        session.clearClassPath();
    }

    @JSExport
    public void putSource(String path, String content) {
        session.putSource(path, content);
    }

    @JSExport
    public void removeSource(String path) {
        session.removeSource(path);
    }

    @JSExport
    public void clearSources() {
        session.clearSources();
    }

    @JSExport
    public WasmCompileResult compile(int release, boolean debugInfo, boolean parameterNames) {
        CompileOutcome outcome = session.compile(new CompileOptions(release, debugInfo, parameterNames));
        WasmDiagnostic[] diagnostics = new WasmDiagnostic[outcome.diagnostics().size()];
        for (int i = 0; i < diagnostics.length; i++) {
            DiagnosticRecord record = outcome.diagnostics().get(i);
            diagnostics[i] = new WasmDiagnostic(record);
        }
        return new WasmCompileResult(outcome.successful(), diagnostics,
                outcome.outputPaths().toArray(String[]::new));
    }

    @JSExport
    public Int8Array outputFile(String path) {
        byte[] data = session.outputFile(path);
        return data == null ? null : Int8Array.copyFromJavaArray(data);
    }
}
