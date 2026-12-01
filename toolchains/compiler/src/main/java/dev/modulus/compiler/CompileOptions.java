package dev.modulus.compiler;

public record CompileOptions(int release, boolean debugInfo, boolean parameterNames) {
    public CompileOptions {
        if (release < 8) {
            throw new IllegalArgumentException("Unsupported Java release: " + release);
        }
    }
}
