package dev.modulus.compiler;

public record DiagnosticRecord(
        String severity,
        String code,
        String message,
        String file,
        int line,
        int column,
        int startPosition,
        int endPosition) {
}
