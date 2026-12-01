import * as monaco from "monaco-editor/editor/editor.api";
import "monaco-editor/languages/definitions/java/register";
import "monaco-editor/language/json/monaco.contribution";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import JsonWorker from "monaco-editor/language/json/json.worker?worker";

self.MonacoEnvironment = {
  getWorker(_workerId: string, label: string) {
    return label === "json" ? new JsonWorker() : new EditorWorker();
  },
};

monaco.editor.defineTheme("modulus", {
  base: "vs-dark",
  inherit: true,
  rules: [
    { token: "keyword", foreground: "ffffff", fontStyle: "bold" },
    { token: "string", foreground: "b8b8b8" },
    { token: "comment", foreground: "6b6b6b", fontStyle: "italic" },
    { token: "number", foreground: "d4d4d4" },
    { token: "type", foreground: "e8e8e8" },
    { token: "annotation", foreground: "a0a0a0" },
  ],
  colors: {
    "editor.background": "#0b0b0b",
    "editor.foreground": "#d8d8d8",
    "editorLineNumber.foreground": "#4a4a4a",
    "editorLineNumber.activeForeground": "#bdbdbd",
    "editor.selectionBackground": "#3a3a3a",
    "editor.lineHighlightBackground": "#141414",
    "editorCursor.foreground": "#ffffff",
    "editorWhitespace.foreground": "#2a2a2a",
    "editorIndentGuide.background1": "#1e1e1e",
    "editorWidget.background": "#121212",
    "editorWidget.border": "#2a2a2a",
    "input.background": "#0b0b0b",
    "focusBorder": "#6a6a6a",
  },
});

export function languageFor(path: string): string {
  if (path.endsWith(".java")) return "java";
  if (path.endsWith(".json") || path.endsWith(".mcmeta")) return "json";
  return "plaintext";
}

export function modelUri(projectId: string, path: string): monaco.Uri {
  return monaco.Uri.from({ scheme: "modulus", authority: projectId, path: `/${path}` });
}

export { monaco };
