package dev.modulus.compiler.wasm;

import dev.modulus.compiler.DiagnosticRecord;
import org.teavm.jso.JSExport;
import org.teavm.jso.JSProperty;

public final class WasmDiagnostic {
    private final DiagnosticRecord record;

    WasmDiagnostic(DiagnosticRecord record) {
        this.record = record;
    }

    @JSExport
    @JSProperty
    public String getSeverity() {
        return record.severity();
    }

    @JSExport
    @JSProperty
    public String getCode() {
        return record.code();
    }

    @JSExport
    @JSProperty
    public String getMessage() {
        return record.message();
    }

    @JSExport
    @JSProperty
    public String getFile() {
        return record.file();
    }

    @JSExport
    @JSProperty
    public int getLine() {
        return record.line();
    }

    @JSExport
    @JSProperty
    public int getColumn() {
        return record.column();
    }

    @JSExport
    @JSProperty
    public int getStartPosition() {
        return record.startPosition();
    }

    @JSExport
    @JSProperty
    public int getEndPosition() {
        return record.endPosition();
    }
}
