package dev.modulus.compiler;

import com.sun.tools.javac.main.JavaCompiler;
import com.sun.tools.javac.main.Option;
import com.sun.tools.javac.util.Context;
import com.sun.tools.javac.util.Options;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import javax.tools.Diagnostic;
import javax.tools.DiagnosticListener;
import javax.tools.JavaFileManager;
import javax.tools.JavaFileObject;

import static com.sun.tools.javac.comp.CompileStates.CompileState;

public final class CompilerSession {
    private FileIndex platform;
    private final Map<String, FileIndex> classPath = new LinkedHashMap<>();
    private final FileIndex sources = new FileIndex(false);
    private final FileIndex output = new FileIndex(false);

    public void setPlatform(byte[] archive) throws IOException {
        platform = FileIndex.fromArchive(archive, true);
        if (platform.get("module-info.class") == null) {
            platform = null;
            throw new IOException("Platform archive has no module-info.class");
        }
    }

    public boolean hasPlatform() {
        return platform != null;
    }

    public int addClassPathArchive(String id, byte[] archive) throws IOException {
        FileIndex index = FileIndex.fromArchive(archive, false);
        classPath.put(id, index);
        return index.size();
    }

    public void removeClassPathArchive(String id) {
        classPath.remove(id);
    }

    public void clearClassPath() {
        classPath.clear();
    }

    public void putSource(String path, String content) {
        if (!path.endsWith(".java")) {
            throw new IllegalArgumentException("Source path must end with .java: " + path);
        }
        sources.put(path, content.getBytes(StandardCharsets.UTF_8));
    }

    public void removeSource(String path) {
        sources.remove(path);
    }

    public void clearSources() {
        sources.clear();
    }

    public byte[] outputFile(String path) {
        MemoryFile file = output.get(path);
        return file == null ? null : file.data();
    }

    public CompileOutcome compile(CompileOptions options) {
        if (platform == null) {
            throw new IllegalStateException("No platform archive loaded");
        }
        output.clear();
        List<DiagnosticRecord> diagnostics = new ArrayList<>();
        Context context = new Context();
        context.put(DiagnosticListener.class, (DiagnosticListener<JavaFileObject>) d -> diagnostics.add(toRecord(d)));
        context.put(JavaFileManager.class, new ModulusFileManager(platform, List.copyOf(classPath.values()),
                sources, output));
        applyOptions(Options.instance(context), options);

        SessionCompiler compiler = new SessionCompiler(context);
        boolean successful;
        try {
            successful = compiler.run(new ArrayList<>(sources.files()));
        } finally {
            compiler.close();
        }
        if (!successful) {
            output.clear();
        }
        List<String> paths = new ArrayList<>();
        for (MemoryFile file : output.files()) {
            paths.add(file.path());
        }
        return new CompileOutcome(successful, diagnostics, paths);
    }

    private static void applyOptions(Options target, CompileOptions options) {
        String release = Integer.toString(options.release());
        target.put(Option.SOURCE, release);
        target.put(Option.TARGET, release);
        target.put("-Xlint:-options", "-Xlint:-options");
        if (options.debugInfo()) {
            target.put(Option.G, Option.G.primaryName);
        }
        if (options.parameterNames()) {
            target.put(Option.PARAMETERS, Option.PARAMETERS.primaryName);
        }
    }

    private static DiagnosticRecord toRecord(Diagnostic<? extends JavaFileObject> diagnostic) {
        JavaFileObject source = diagnostic.getSource();
        return new DiagnosticRecord(
                severityOf(diagnostic.getKind()),
                diagnostic.getCode(),
                diagnostic.getMessage(Locale.ENGLISH),
                source == null ? null : source.getName(),
                (int) diagnostic.getLineNumber(),
                (int) diagnostic.getColumnNumber(),
                (int) diagnostic.getStartPosition(),
                (int) diagnostic.getEndPosition());
    }

    private static String severityOf(Diagnostic.Kind kind) {
        return switch (kind) {
            case ERROR -> "error";
            case WARNING, MANDATORY_WARNING -> "warning";
            default -> "note";
        };
    }

    private static final class SessionCompiler extends JavaCompiler {
        SessionCompiler(Context context) {
            super(context);
        }

        boolean run(List<JavaFileObject> files) {
            syms.unnamedModule.visiblePackages = new LinkedHashMap<>();
            syms.unnamedModule.readModules = Set.of(syms.unnamedModule, syms.java_base);
            syms.java_base.complete();
            for (var export : syms.java_base.exports) {
                syms.unnamedModule.visiblePackages.put(export.packge.fullname, export.packge);
            }
            var units = stopIfError(CompileState.ENTER, parseFiles(files));
            enterTrees(stopIfError(CompileState.ENTER, initModules(units)));
            generate(desugar(flow(attribute(todo))));
            return log.nerrors == 0;
        }
    }
}
