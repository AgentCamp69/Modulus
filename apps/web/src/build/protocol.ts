import type { BuildSummary } from "./summary";

export type JavaRelease = 21 | 25;

export interface SourceFile {
  path: string;
  text: string;
}

export interface ResourceFile {
  path: string;
  bytes: ArrayBuffer;
}

export interface ProjectBuild {
  modId: string;
  javaRelease: JavaRelease;
  debugInfo: boolean;
  parameterNames: boolean;
  manifest: [string, string][];
  sources: SourceFile[];
  classPath: string[];
}

export interface ToolchainLocation {
  compilerModule: string;
  compilerRuntime: string;
  platforms: Partial<Record<JavaRelease, string>>;
}

export type WorkerRequest =
  | { type: "init"; toolchain: ToolchainLocation; cancelFlag: SharedArrayBuffer | null }
  | { type: "set-classpath"; id: string; bytes: ArrayBuffer }
  | { type: "remove-classpath"; id: string }
  | { type: "build"; buildId: number; project: ProjectBuild; resources: ResourceFile[] };

export type WorkerEvent =
  | { type: "ready"; releases: JavaRelease[] }
  | { type: "classpath-stored"; id: string }
  | { type: "stage"; buildId: number; stage: string; index: number; count: number }
  | { type: "finished"; buildId: number; summary: BuildSummary; jar: ArrayBuffer | null; durationMs: number }
  | { type: "failure"; buildId: number | null; message: string };
