package dev.modulus.compiler;

import java.util.List;

public record CompileOutcome(boolean successful, List<DiagnosticRecord> diagnostics, List<String> outputPaths) {
}
