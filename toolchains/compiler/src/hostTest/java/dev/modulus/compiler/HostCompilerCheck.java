package dev.modulus.compiler;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

public final class HostCompilerCheck {
    private static int failures;

    private HostCompilerCheck() {
    }

    public static void main(String[] args) throws Exception {
        CompilerSession session = new CompilerSession();
        session.setPlatform(Files.readAllBytes(Path.of(args[0])));
        int release = Integer.parseInt(args[1]);

        session.putSource("demo/Shapes.java", """
                package demo;
                public sealed interface Shapes permits Shapes.Circle, Shapes.Square {
                    record Circle(double r) implements Shapes {}
                    record Square(double side) implements Shapes {}
                    static double area(Shapes s) {
                        return switch (s) {
                            case Circle(double r) -> Math.PI * r * r;
                            case Square(double side) -> side * side;
                        };
                    }
                }
                """);
        session.putSource("demo/Main.java", """
                package demo;
                import java.util.List;
                import java.util.stream.Collectors;
                public class Main {
                    public static void main(String[] args) {
                        var shapes = List.<Shapes>of(new Shapes.Circle(1), new Shapes.Square(2));
                        System.out.println(shapes.stream().map(s -> "%.2f".formatted(Shapes.area(s)))
                                .collect(Collectors.joining(",")));
                    }
                }
                """);
        CompileOutcome ok = session.compile(new CompileOptions(release, true, true));
        check(ok.successful(), "valid program compiles: " + ok.diagnostics());
        check(ok.outputPaths().contains("demo/Main.class"), "Main.class produced: " + ok.outputPaths());
        byte[] main = session.outputFile("demo/Main.class");
        int major = ((main[6] & 0xff) << 8) | (main[7] & 0xff);
        check(major == release + 44, "class major version " + major);

        session.putSource("demo/Broken.java", """
                package demo;
                import does.not.Exist;
                public class Broken { int x = "text"; }
                """);
        CompileOutcome broken = session.compile(new CompileOptions(release, true, false));
        check(!broken.successful(), "broken program fails");
        List<DiagnosticRecord> errors = broken.diagnostics().stream().filter(d -> d.severity().equals("error")).toList();
        check(errors.size() == 2, "two errors reported: " + errors);
        check(errors.stream().allMatch(d -> "demo/Broken.java".equals(d.file()) && d.line() > 0), "errors located");
        check(broken.outputPaths().isEmpty(), "no outputs on failure");

        if (args.length > 2) {
            session.removeSource("demo/Broken.java");
            CompileOutcome again = session.compile(new CompileOptions(release, true, true));
            Path out = Path.of(args[2]);
            for (String path : again.outputPaths()) {
                Path target = out.resolve(path);
                Files.createDirectories(target.getParent());
                Files.write(target, session.outputFile(path));
            }
        }
        System.out.println(failures == 0 ? "PASS" : "FAIL (" + failures + ")");
        System.exit(failures == 0 ? 0 : 1);
    }

    private static void check(boolean condition, String description) {
        System.out.println((condition ? "  ok   " : "  FAIL ") + description);
        if (!condition) {
            failures++;
        }
    }
}
