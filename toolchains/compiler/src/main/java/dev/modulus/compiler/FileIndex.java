package dev.modulus.compiler;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import javax.tools.JavaFileObject;

final class FileIndex {
    private final Map<String, MemoryFile> byPath = new LinkedHashMap<>();
    private final Map<String, List<MemoryFile>> byPackage = new HashMap<>();
    private final boolean platform;

    FileIndex(boolean platform) {
        this.platform = platform;
    }

    static FileIndex fromArchive(byte[] archive, boolean platform) throws IOException {
        FileIndex index = new FileIndex(platform);
        try (ZipInputStream input = new ZipInputStream(new ByteArrayInputStream(archive))) {
            ZipEntry entry;
            while ((entry = input.getNextEntry()) != null) {
                String name = entry.getName();
                if (entry.isDirectory() || !name.endsWith(".class") || name.startsWith("META-INF/")) {
                    continue;
                }
                if (!platform && name.equals("module-info.class")) {
                    continue;
                }
                index.put(name, input.readAllBytes());
            }
        }
        return index;
    }

    MemoryFile put(String path, byte[] data) {
        MemoryFile file = new MemoryFile(path, data, platform);
        MemoryFile previous = byPath.put(path, file);
        List<MemoryFile> siblings = byPackage.computeIfAbsent(packageOf(path), key -> new ArrayList<>());
        if (previous != null) {
            siblings.remove(previous);
        }
        siblings.add(file);
        return file;
    }

    void remove(String path) {
        MemoryFile removed = byPath.remove(path);
        if (removed != null) {
            byPackage.get(packageOf(path)).remove(removed);
        }
    }

    void clear() {
        byPath.clear();
        byPackage.clear();
    }

    MemoryFile get(String path) {
        return byPath.get(path);
    }

    Collection<MemoryFile> files() {
        return byPath.values();
    }

    int size() {
        return byPath.size();
    }

    void collect(String packageName, Set<JavaFileObject.Kind> kinds, boolean recurse, List<JavaFileObject> into) {
        String packagePath = packageName.replace('.', '/');
        if (!recurse) {
            addMatching(byPackage.get(packagePath), kinds, into);
            return;
        }
        String prefix = packagePath.isEmpty() ? "" : packagePath + "/";
        for (Map.Entry<String, List<MemoryFile>> entry : byPackage.entrySet()) {
            String candidate = entry.getKey();
            if (candidate.equals(packagePath) || candidate.startsWith(prefix)) {
                addMatching(entry.getValue(), kinds, into);
            }
        }
    }

    private static void addMatching(List<MemoryFile> files, Set<JavaFileObject.Kind> kinds,
            List<JavaFileObject> into) {
        if (files == null) {
            return;
        }
        for (MemoryFile file : files) {
            if (kinds.contains(file.getKind())) {
                into.add(file);
            }
        }
    }

    static String packageOf(String path) {
        int slash = path.lastIndexOf('/');
        return slash < 0 ? "" : path.substring(0, slash);
    }
}
