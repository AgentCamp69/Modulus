import type { JavacHost } from "../engine/generated/modulus_engine";
import type { TeaVmCompiler, TeaVmCompilerModule } from "./teavm";

interface HostCompileRequest {
  release: number;
  debugInfo: boolean;
  parameterNames: boolean;
  sources: { path: string; text: string }[];
}

interface PlatformCompiler {
  compiler: TeaVmCompiler;
  archives: Set<string>;
}

function asInt8(bytes: Uint8Array): Int8Array {
  return new Int8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
}

export class TeaVmJavacHost implements JavacHost {
  private readonly compilers = new Map<number, PlatformCompiler>();
  private active: PlatformCompiler | null = null;

  constructor(
    private readonly module: TeaVmCompilerModule,
    private readonly platforms: ReadonlyMap<number, Uint8Array>,
  ) {}

  hasPlatform(release: number): boolean {
    return this.platforms.has(release);
  }

  usePlatform(release: number): void {
    let entry = this.compilers.get(release);
    if (!entry) {
      const platform = this.platforms.get(release);
      if (!platform) throw new Error(`no Java ${release} platform archive is loaded`);
      const compiler = this.module.createCompiler();
      compiler.setPlatform(asInt8(platform));
      entry = { compiler, archives: new Set() };
      this.compilers.set(release, entry);
    }
    this.active = entry;
  }

  hasClassPathArchive(id: string): boolean {
    return this.current().archives.has(id);
  }

  addClassPathArchive(id: string, bytes: Uint8Array): void {
    const entry = this.current();
    entry.compiler.addClassPathArchive(id, asInt8(bytes));
    entry.archives.add(id);
  }

  retainClassPathArchives(ids: string[]): void {
    const entry = this.current();
    const keep = new Set(ids);
    for (const id of entry.archives) {
      if (!keep.has(id)) {
        entry.compiler.removeClassPathArchive(id);
        entry.archives.delete(id);
      }
    }
  }

  compile(requestJson: string): string {
    const request = JSON.parse(requestJson) as HostCompileRequest;
    const { compiler } = this.current();
    compiler.clearSources();
    for (const source of request.sources) {
      compiler.putSource(source.path, source.text);
    }
    const result = compiler.compile(request.release, request.debugInfo, request.parameterNames);
    return JSON.stringify({
      successful: result.successful,
      diagnostics: Array.from(result.diagnostics, (d) => ({
        severity: d.severity,
        code: d.code,
        message: d.message,
        file: d.file,
        line: d.line,
        column: d.column,
        startPosition: d.startPosition,
        endPosition: d.endPosition,
      })),
      outputPaths: Array.from(result.outputPaths),
    });
  }

  outputFile(path: string): Uint8Array {
    const bytes = this.current().compiler.outputFile(path);
    if (!bytes) throw new Error(`compiler has no output ${path}`);
    return new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }

  private current(): PlatformCompiler {
    if (!this.active) throw new Error("no platform selected");
    return this.active;
  }
}
