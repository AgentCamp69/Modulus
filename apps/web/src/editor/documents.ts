import type { ProjectFiles } from "../storage/projectFiles";
import { languageFor, modelUri, monaco } from "./monaco";

interface Document {
  model: monaco.editor.ITextModel;
  savedVersion: number;
  listener: monaco.IDisposable;
}

const decoder = new TextDecoder("utf-8", { fatal: true });
const encoder = new TextEncoder();

export function isTextFile(path: string): boolean {
  return /\.(java|json|toml|txt|md|mcmeta|accesswidener|classtweaker|properties|cfg|lang|snbt|mcfunction)$/.test(path);
}

export class DocumentSet {
  private readonly documents = new Map<string, Document>();

  constructor(
    private readonly projectId: string,
    private readonly storage: ProjectFiles,
    private readonly onDirtyChange: (dirty: ReadonlySet<string>) => void,
  ) {}

  async open(path: string): Promise<monaco.editor.ITextModel> {
    const existing = this.documents.get(path);
    if (existing) return existing.model;
    const bytes = await this.storage.read(path);
    let text: string;
    try {
      text = decoder.decode(bytes);
    } catch {
      throw new Error(`${path} is not UTF-8 text`);
    }
    const uri = modelUri(this.projectId, path);
    monaco.editor.getModel(uri)?.dispose();
    const model = monaco.editor.createModel(text, languageFor(path), uri);
    const document: Document = {
      model,
      savedVersion: model.getAlternativeVersionId(),
      listener: model.onDidChangeContent(() => this.onDirtyChange(this.dirty())),
    };
    this.documents.set(path, document);
    return model;
  }

  model(path: string): monaco.editor.ITextModel | null {
    return this.documents.get(path)?.model ?? null;
  }

  dirty(): Set<string> {
    const dirty = new Set<string>();
    for (const [path, document] of this.documents) {
      if (document.model.getAlternativeVersionId() !== document.savedVersion) dirty.add(path);
    }
    return dirty;
  }

  async save(path: string): Promise<void> {
    const document = this.documents.get(path);
    if (!document) return;
    const version = document.model.getAlternativeVersionId();
    await this.storage.write(path, encoder.encode(document.model.getValue()));
    document.savedVersion = version;
    this.onDirtyChange(this.dirty());
  }

  async saveAll(): Promise<number> {
    const dirty = [...this.dirty()];
    for (const path of dirty) await this.save(path);
    return dirty.length;
  }

  replace(path: string, text: string): void {
    const document = this.documents.get(path);
    if (!document) return;
    document.model.setValue(text);
    document.savedVersion = document.model.getAlternativeVersionId();
    this.onDirtyChange(this.dirty());
  }

  close(path: string): void {
    const document = this.documents.get(path);
    if (!document) return;
    document.listener.dispose();
    document.model.dispose();
    this.documents.delete(path);
    this.onDirtyChange(this.dirty());
  }

  rename(from: string, to: string): void {
    const document = this.documents.get(from);
    if (!document) return;
    const text = document.model.getValue();
    const dirty = document.model.getAlternativeVersionId() !== document.savedVersion;
    this.close(from);
    const model = monaco.editor.createModel(text, languageFor(to), modelUri(this.projectId, to));
    this.documents.set(to, {
      model,
      savedVersion: dirty ? -1 : model.getAlternativeVersionId(),
      listener: model.onDidChangeContent(() => this.onDirtyChange(this.dirty())),
    });
    this.onDirtyChange(this.dirty());
  }

  text(path: string): string | null {
    return this.documents.get(path)?.model.getValue() ?? null;
  }

  setMarkers(markers: Map<string, monaco.editor.IMarkerData[]>): void {
    for (const [path, document] of this.documents) {
      monaco.editor.setModelMarkers(document.model, "modulus", markers.get(path) ?? []);
    }
  }

  dispose(): void {
    for (const path of [...this.documents.keys()]) this.close(path);
  }
}
