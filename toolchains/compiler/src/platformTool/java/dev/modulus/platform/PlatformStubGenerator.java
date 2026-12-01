package dev.modulus.platform;

import java.io.IOException;
import java.io.OutputStream;
import java.lang.module.ModuleDescriptor;
import java.net.URI;
import java.nio.file.FileSystem;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.FieldVisitor;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.ModuleVisitor;
import org.objectweb.asm.Opcodes;

public final class PlatformStubGenerator {
    private static final Set<String> EXTRA_MODULES = Set.of("jdk.unsupported");
    private static final Set<String> COMPILER_SUPPORT_CLASSES = Set.of(
            "jdk/internal/javac/PreviewFeature.class",
            "jdk/internal/javac/PreviewFeature$Feature.class",
            "jdk/internal/javac/ParticipatesInPreview.class",
            "jdk/internal/javac/Restricted.class");

    private PlatformStubGenerator() {
    }

    public static void main(String[] args) throws IOException {
        if (args.length != 2) {
            System.err.println("usage: PlatformStubGenerator <jdk-home> <output.zip>");
            System.exit(2);
        }
        Path jdkHome = Path.of(args[0]);
        Path output = Path.of(args[1]);
        Files.createDirectories(output.getParent());

        Map<String, byte[]> classes = new TreeMap<>();
        Set<String> packages = new TreeSet<>();
        try (FileSystem jrt = FileSystems.newFileSystem(URI.create("jrt:/"), Map.of("java.home", jdkHome.toString()))) {
            for (Path module : listModules(jrt)) {
                collectModule(module, classes, packages);
            }
        }

        try (OutputStream file = Files.newOutputStream(output);
                ZipOutputStream zip = new ZipOutputStream(file)) {
            writeEntry(zip, "module-info.class", syntheticModuleInfo(packages));
            for (Map.Entry<String, byte[]> entry : classes.entrySet()) {
                writeEntry(zip, entry.getKey(), entry.getValue());
            }
        }
        System.out.printf("%s: %d classes in %d packages%n", output.getFileName(), classes.size(), packages.size());
    }

    private static List<Path> listModules(FileSystem jrt) throws IOException {
        List<Path> modules = new ArrayList<>();
        try (Stream<Path> stream = Files.list(jrt.getPath("/modules"))) {
            stream.forEach(module -> {
                String name = module.getFileName().toString();
                if (name.startsWith("java.") || EXTRA_MODULES.contains(name)) {
                    modules.add(module);
                }
            });
        }
        modules.sort(null);
        return modules;
    }

    private static void collectModule(Path module, Map<String, byte[]> classes, Set<String> packages)
            throws IOException {
        Set<String> exported = exportedPackages(module.resolve("module-info.class"));
        try (Stream<Path> files = Files.walk(module)) {
            for (Path file : (Iterable<Path>) files::iterator) {
                String relative = module.relativize(file).toString();
                if (!relative.endsWith(".class") || relative.equals("module-info.class")) {
                    continue;
                }
                int slash = relative.lastIndexOf('/');
                String packageName = slash < 0 ? "" : relative.substring(0, slash);
                if (COMPILER_SUPPORT_CLASSES.contains(relative)) {
                    classes.put(relative, stripClass(Files.readAllBytes(file)));
                    continue;
                }
                if (!exported.contains(packageName)) {
                    continue;
                }
                packages.add(packageName);
                classes.put(relative, stripClass(Files.readAllBytes(file)));
            }
        }
    }

    private static Set<String> exportedPackages(Path moduleInfo) throws IOException {
        ModuleDescriptor descriptor = ModuleDescriptor.read(Files.newInputStream(moduleInfo));
        Set<String> result = new TreeSet<>();
        for (ModuleDescriptor.Exports export : descriptor.exports()) {
            if (!export.isQualified()) {
                result.add(export.source().replace('.', '/'));
            }
        }
        return result;
    }

    private static byte[] stripClass(byte[] bytes) {
        ClassReader reader = new ClassReader(bytes);
        ClassWriter writer = new ClassWriter(0);
        reader.accept(new PrivateMemberFilter(writer), ClassReader.SKIP_CODE | ClassReader.SKIP_DEBUG
                | ClassReader.SKIP_FRAMES);
        return writer.toByteArray();
    }

    private static byte[] syntheticModuleInfo(Set<String> packages) {
        ClassWriter writer = new ClassWriter(0);
        writer.visit(Opcodes.V21, Opcodes.ACC_MODULE, "module-info", null, null, null);
        ModuleVisitor module = writer.visitModule("java.base", Opcodes.ACC_OPEN, null);
        for (String packageName : packages) {
            module.visitExport(packageName, 0, (String[]) null);
        }
        module.visitEnd();
        writer.visitEnd();
        return writer.toByteArray();
    }

    private static void writeEntry(ZipOutputStream zip, String name, byte[] data) throws IOException {
        ZipEntry entry = new ZipEntry(name);
        entry.setTime(0);
        zip.putNextEntry(entry);
        zip.write(data);
        zip.closeEntry();
    }

    private static final class PrivateMemberFilter extends ClassVisitor {
        PrivateMemberFilter(ClassVisitor delegate) {
            super(Opcodes.ASM9, delegate);
        }

        @Override
        public FieldVisitor visitField(int access, String name, String descriptor, String signature, Object value) {
            if ((access & Opcodes.ACC_PRIVATE) != 0) {
                return null;
            }
            return super.visitField(access, name, descriptor, signature, value);
        }

        @Override
        public MethodVisitor visitMethod(int access, String name, String descriptor, String signature,
                String[] exceptions) {
            if ((access & Opcodes.ACC_PRIVATE) != 0) {
                return null;
            }
            return super.visitMethod(access, name, descriptor, signature, exceptions);
        }
    }
}
