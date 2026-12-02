// Java naming rules shared by the new-project and new-file dialogs.

// Reserved words and literals: none of them can be a class name or a package segment.
export const JAVA_RESERVED = new Set([
  "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue",
  "default", "do", "double", "else", "enum", "extends", "final", "finally", "float", "for", "goto", "if",
  "implements", "import", "instanceof", "int", "interface", "long", "native", "new", "package", "private",
  "protected", "public", "return", "short", "static", "strictfp", "super", "switch", "synchronized", "this",
  "throw", "throws", "transient", "try", "void", "volatile", "while", "true", "false", "null", "_",
]);

const IDENTIFIER = /^[A-Za-z_$][A-Za-z0-9_$]*$/;

/** A legal Java identifier: class name or one package segment. */
export function isJavaIdentifier(name: string): boolean {
  return IDENTIFIER.test(name) && !JAVA_RESERVED.has(name);
}

/** A legal dotted package name such as com.example.mymod. */
export function isJavaPackage(name: string): boolean {
  return name.split(".").every(isJavaIdentifier);
}
