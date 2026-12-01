package dev.modulus.compiler;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.io.Reader;
import java.io.Writer;
import java.io.OutputStreamWriter;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import javax.lang.model.element.Modifier;
import javax.lang.model.element.NestingKind;
import javax.tools.JavaFileObject;

final class MemoryFile implements JavaFileObject {
    private final String path;
    private final Kind kind;
    private final boolean platform;
    private byte[] data;

    MemoryFile(String path, byte[] data, boolean platform) {
        this.path = path;
        this.data = data;
        this.platform = platform;
        this.kind = kindOf(path);
    }

    static Kind kindOf(String path) {
        if (path.endsWith(".java")) {
            return Kind.SOURCE;
        }
        if (path.endsWith(".class")) {
            return Kind.CLASS;
        }
        if (path.endsWith(".html")) {
            return Kind.HTML;
        }
        return Kind.OTHER;
    }

    String path() {
        return path;
    }

    byte[] data() {
        return data;
    }

    boolean isPlatform() {
        return platform;
    }

    String binaryName() {
        int extension = path.lastIndexOf('.');
        return path.substring(0, extension).replace('/', '.');
    }

    @Override
    public Kind getKind() {
        return kind;
    }

    @Override
    public boolean isNameCompatible(String simpleName, Kind kind) {
        if (kind != this.kind) {
            return false;
        }
        String fileName = simpleName + kind.extension;
        return path.equals(fileName) || path.endsWith("/" + fileName);
    }

    @Override
    public NestingKind getNestingKind() {
        return null;
    }

    @Override
    public Modifier getAccessLevel() {
        return null;
    }

    @Override
    public URI toUri() {
        return URI.create("memory:///" + path);
    }

    @Override
    public String getName() {
        return path;
    }

    @Override
    public InputStream openInputStream() {
        return new ByteArrayInputStream(data);
    }

    @Override
    public OutputStream openOutputStream() {
        return new ByteArrayOutputStream() {
            @Override
            public void close() {
                data = toByteArray();
            }
        };
    }

    @Override
    public Reader openReader(boolean ignoreEncodingErrors) {
        return new InputStreamReader(openInputStream(), StandardCharsets.UTF_8);
    }

    @Override
    public CharSequence getCharContent(boolean ignoreEncodingErrors) {
        return new String(data, StandardCharsets.UTF_8);
    }

    @Override
    public Writer openWriter() {
        return new OutputStreamWriter(openOutputStream(), StandardCharsets.UTF_8);
    }

    @Override
    public long getLastModified() {
        return 0;
    }

    @Override
    public boolean delete() {
        return false;
    }

    @Override
    public String toString() {
        return path;
    }
}
