import { useEffect, useRef } from "react";
import { monaco } from "../editor/monaco";
import type { Preferences } from "./preferences";

export interface Reveal {
  path: string;
  line: number;
  column: number;
  serial: number;
}

interface EditorPaneProps {
  tabs: string[];
  active: string | null;
  dirty: ReadonlySet<string>;
  model: monaco.editor.ITextModel | null;
  preferences: Preferences;
  reveal: Reveal | null;
  onSelect: (path: string) => void;
  onClose: (path: string) => void;
  onSave: () => void;
}

export function EditorPane({ tabs, active, dirty, model, preferences, reveal, onSelect, onClose, onSave }: EditorPaneProps) {
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  const save = useRef(onSave);
  save.current = onSave;

  useEffect(() => {
    if (!host.current) return;
    const instance = monaco.editor.create(host.current, {
      theme: "modulus",
      automaticLayout: true,
      fontFamily: getComputedStyle(document.documentElement).getPropertyValue("--mono"),
      scrollBeyondLastLine: false,
      renderLineHighlight: "line",
      tabSize: 4,
      insertSpaces: true,
      model: null,
    });
    instance.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => save.current());
    editor.current = instance;
    return () => instance.dispose();
  }, []);

  useEffect(() => {
    editor.current?.updateOptions({
      fontSize: preferences.fontSize,
      wordWrap: preferences.wordWrap ? "on" : "off",
      minimap: { enabled: preferences.minimap },
    });
  }, [preferences]);

  useEffect(() => {
    const instance = editor.current;
    if (instance && instance.getModel() !== model) instance.setModel(model);
  }, [model]);

  useEffect(() => {
    const instance = editor.current;
    if (!instance || !reveal || !model || reveal.path !== active) return;
    const position = { lineNumber: Math.max(1, reveal.line), column: Math.max(1, reveal.column) };
    instance.setPosition(position);
    instance.revealPositionInCenter(position);
    instance.focus();
  }, [reveal, model, active]);

  return (
    <>
      <div className="tabs" role="tablist">
        {tabs.map((path) => (
          <div
            key={path}
            role="tab"
            aria-selected={path === active}
            className={`tab ${path === active ? "active" : ""}`}
            title={path}
            onClick={() => onSelect(path)}
            onAuxClick={(event) => event.button === 1 && onClose(path)}
          >
            <span>{path.split("/").pop()}</span>
            {dirty.has(path) ? <span className="dirty" aria-label="unsaved changes" /> : null}
            <button
              className="ghost"
              aria-label={`Close ${path}`}
              onClick={(event) => {
                event.stopPropagation();
                onClose(path);
              }}
            >
              ×
            </button>
          </div>
        ))}
      </div>
      <div className="editor-host">
        <div ref={host} style={{ position: "absolute", inset: 0 }} />
        {!model && <div className="editor-empty">Open a file from the explorer.</div>}
      </div>
    </>
  );
}
