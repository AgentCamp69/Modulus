package dev.modulus.compiler;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Set;
import javax.tools.FileObject;
import javax.tools.JavaFileManager;
import javax.tools.JavaFileObject;
import javax.tools.StandardLocation;

final class ModulusFileManager implements JavaFileManager {
    private static final String PLATFORM_MODULE = "java.base";

    private final FileIndex platform;
    private final List<FileIndex> classPath;
    private final FileIndex sources;
    private final FileIndex output;

    ModulusFileManager(FileIndex platform, List<FileIndex> classPath, FileIndex sources, FileIndex output) {
        this.platform = platform;
        this.classPath = classPath;
        this.sources = sources;
        this.output = output;
    }

    @Override
    public ClassLoader getClassLoader(Location location) {
        return null;
    }

    @Override
    public Iterable<JavaFileObject> list(Location location, String packageName, Set<JavaFileObject.Kind> kinds,
            boolean recurse) {
        List<JavaFileObject> result = new ArrayList<>();
        for (FileIndex index : indicesFor(location)) {
            index.collect(packageName, kinds, recurse, result);
        }
        return result;
    }

    @Override
    public String inferBinaryName(Location location, JavaFileObject file) {
        return file instanceof MemoryFile memoryFile ? memoryFile.binaryName() : null;
    }

    @Override
    public boolean isSameFile(FileObject a, FileObject b) {
        return a == b;
    }

    @Override
    public boolean handleOption(String current, Iterator<String> remaining) {
        return false;
    }

    @Override
    public boolean hasLocation(Location location) {
        return location == StandardLocation.SOURCE_PATH
                || location == StandardLocation.CLASS_PATH
                || location == StandardLocation.CLASS_OUTPUT
                || location == StandardLocation.PLATFORM_CLASS_PATH;
    }

    @Override
    public JavaFileObject getJavaFileForInput(Location location, String className, JavaFileObject.Kind kind) {
        return find(location, className.replace('.', '/') + kind.extension);
    }

    @Override
    public JavaFileObject getJavaFileForOutput(Location location, String className, JavaFileObject.Kind kind,
            FileObject sibling) {
        return createOutput(location, className.replace('.', '/') + kind.extension);
    }

    @Override
    public FileObject getFileForInput(Location location, String packageName, String relativeName) {
        return find(location, resolve(packageName, relativeName));
    }

    @Override
    public FileObject getFileForOutput(Location location, String packageName, String relativeName,
            FileObject sibling) {
        return createOutput(location, resolve(packageName, relativeName));
    }

    @Override
    public void flush() {
    }

    @Override
    public void close() {
    }

    @Override
    public int isSupportedOption(String option) {
        return -1;
    }

    @Override
    public Iterable<Set<Location>> listLocationsForModules(Location location) {
        return List.of(Set.of(StandardLocation.PLATFORM_CLASS_PATH));
    }

    @Override
    public Location getLocationForModule(Location location, String moduleName) {
        return PLATFORM_MODULE.equals(moduleName) ? StandardLocation.PLATFORM_CLASS_PATH : null;
    }

    @Override
    public Location getLocationForModule(Location location, JavaFileObject file) {
        if (file instanceof MemoryFile memoryFile && memoryFile.isPlatform()) {
            return StandardLocation.PLATFORM_CLASS_PATH;
        }
        return null;
    }

    @Override
    public String inferModuleName(Location location) {
        return location == StandardLocation.PLATFORM_CLASS_PATH ? PLATFORM_MODULE : null;
    }

    private List<FileIndex> indicesFor(Location location) {
        if (location == StandardLocation.PLATFORM_CLASS_PATH) {
            return List.of(platform);
        }
        if (location == StandardLocation.CLASS_PATH) {
            return classPath;
        }
        if (location == StandardLocation.SOURCE_PATH) {
            return List.of(sources);
        }
        if (location == StandardLocation.CLASS_OUTPUT) {
            return List.of(output);
        }
        return List.of();
    }

    private MemoryFile find(Location location, String path) {
        for (FileIndex index : indicesFor(location)) {
            MemoryFile file = index.get(path);
            if (file != null) {
                return file;
            }
        }
        return null;
    }

    private MemoryFile createOutput(Location location, String path) {
        if (location != StandardLocation.CLASS_OUTPUT && location != StandardLocation.SOURCE_OUTPUT) {
            throw new IllegalArgumentException("Unsupported output location: " + location.getName());
        }
        MemoryFile existing = output.get(path);
        return existing != null ? existing : output.put(path, new byte[0]);
    }

    private static String resolve(String packageName, String relativeName) {
        return packageName.isEmpty() ? relativeName : packageName.replace('.', '/') + "/" + relativeName;
    }
}
