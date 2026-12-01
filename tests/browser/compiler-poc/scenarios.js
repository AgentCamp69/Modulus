const SHAPES = `package demo;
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
`;

const MAIN = `package demo;
import java.util.List;
import java.util.stream.Collectors;
public class Main {
    public static void main(String[] args) {
        var shapes = List.<Shapes>of(new Shapes.Circle(1), new Shapes.Square(2));
        System.out.println(shapes.stream().map(s -> "%.2f".formatted(Shapes.area(s)))
                .collect(Collectors.joining(",")));
    }
}
`;

const BROKEN = `package demo;
import does.not.Exist;
public class Broken { int x = "text"; }
`;

export const scenarios = [
  { name: "java21-valid", release: 21, sources: { "demo/Shapes.java": SHAPES, "demo/Main.java": MAIN } },
  { name: "java25-valid", release: 25, sources: { "demo/Shapes.java": SHAPES, "demo/Main.java": MAIN } },
  { name: "java21-broken", release: 21, sources: { "demo/Broken.java": BROKEN } },
];

export function check(scenario, result) {
  const problems = [];
  const expectedMajor = scenario.release + 44;
  if (scenario.name.endsWith("valid")) {
    if (!result.successful || !result.coldSuccessful) problems.push("expected success");
    const paths = result.outputs.map((o) => o.path).sort();
    const expected = ["demo/Main.class", "demo/Shapes$Circle.class", "demo/Shapes$Square.class", "demo/Shapes.class"];
    if (JSON.stringify(paths) !== JSON.stringify(expected)) problems.push(`outputs ${paths}`);
    for (const output of result.outputs) {
      if (output.magic !== 0xcafebabe) problems.push(`${output.path} bad magic`);
      if (output.major !== expectedMajor) problems.push(`${output.path} major ${output.major}`);
    }
    if (result.diagnostics.some((d) => d.severity === "error")) problems.push("unexpected errors");
  } else {
    if (result.successful) problems.push("expected failure");
    if (result.outputs.length) problems.push("outputs produced on failure");
    const errors = result.diagnostics.filter((d) => d.severity === "error");
    const located = errors.filter((d) => d.file === "demo/Broken.java" && d.line > 0 && d.column > 0);
    if (errors.length !== 2 || located.length !== 2) problems.push(`errors ${JSON.stringify(errors)}`);
  }
  return problems;
}
