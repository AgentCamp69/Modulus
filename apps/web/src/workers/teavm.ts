export interface TeaVmDiagnostic {
  readonly severity: string;
  readonly code: string | null;
  readonly message: string;
  readonly file: string | null;
  readonly line: number;
  readonly column: number;
  readonly startPosition: number;
  readonly endPosition: number;
}

export interface TeaVmCompileResult {
  readonly successful: boolean;
  readonly diagnostics: ArrayLike<TeaVmDiagnostic>;
  readonly outputPaths: ArrayLike<string>;
}

export interface TeaVmCompiler {
  setPlatform(archive: Int8Array): void;
  addClassPathArchive(id: string, archive: Int8Array): number;
  removeClassPathArchive(id: string): void;
  clearSources(): void;
  putSource(path: string, content: string): void;
  compile(release: number, debugInfo: boolean, parameterNames: boolean): TeaVmCompileResult;
  outputFile(path: string): Int8Array | null;
}

export interface TeaVmCompilerModule {
  createCompiler(): TeaVmCompiler;
}

interface TeaVmRuntime {
  load(path: string): Promise<{ exports: TeaVmCompilerModule }>;
}

export async function loadCompilerModule(runtimeUrl: string, moduleUrl: string): Promise<TeaVmCompilerModule> {
  const runtime = (await import(/* @vite-ignore */ runtimeUrl)) as TeaVmRuntime;
  return (await runtime.load(moduleUrl)).exports;
}
