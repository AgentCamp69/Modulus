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

export interface EnvironmentTarget {
  minecraft: string;
  loader: string;
  fabricApi: string;
  yarn?: string;
}

export interface RequiredLibrary {
  coordinate: string;
  path: string;
  sha1: string;
  size: number;
}

export interface EnvironmentSummary {
  minecraft: string;
  javaRelease: number;
  loader: string;
  fabricApi: string[];
  mappings: string;
  runtimeNamespace: string;
  libraries: number;
  minecraftClasses: number;
  classpathBytes: number;
  classPath: string[];
}

export interface ProjectBuild {
  modId: string;
  javaRelease: JavaRelease;
  debugInfo: boolean;
  parameterNames: boolean;
  manifest: [string, string][];
  sources: SourceFile[];
  classPath: string[];
  useEnvironment: boolean;
}

export interface ProjectFile {
  path: string;
  bytes: ArrayBuffer;
}

export interface ProjectConfig {
  project: { name: string; mod_id: string; version: string; package: string };
  minecraft: { version: string; java: number; yarn?: string };
  fabric: { loader: string; api: string };
  layout: { sources: string; resources: string };
}

export interface ProjectLayout {
  config: ProjectConfig;
  sources: string[];
  resources: string[];
  ignored: string[];
}

export interface RetargetInput {
  minecraft: string;
  java: number;
  loader: string;
  fabricApi: string;
  yarn: string | null;
}

export type ProjectOperation =
  | { kind: "template"; config: ProjectConfig }
  | { kind: "import"; archive: ArrayBuffer }
  | { kind: "export"; files: ProjectFile[] }
  | { kind: "retarget"; files: ProjectFile[]; target: RetargetInput }
  | { kind: "analyze"; files: ProjectFile[] };

export interface ProjectResult {
  files: ProjectFile[] | null;
  archive: ArrayBuffer | null;
  layout: ProjectLayout | null;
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
  | { type: "build"; buildId: number; project: ProjectBuild; resources: ResourceFile[] }
  | { type: "prepare-environment"; requestId: number; target: EnvironmentTarget; libraryFiles: File[] }
  | { type: "project"; requestId: number; operation: ProjectOperation }
  | { type: "build-project"; buildId: number; files: ProjectFile[] };

export type WorkerEvent =
  | { type: "ready"; releases: JavaRelease[] }
  | { type: "classpath-stored"; id: string }
  | { type: "stage"; buildId: number; stage: string; index: number; count: number }
  | { type: "finished"; buildId: number; summary: BuildSummary; jar: ArrayBuffer | null; durationMs: number }
  | { type: "failure"; buildId: number | null; message: string }
  | { type: "environment-progress"; requestId: number; step: string; detail: string }
  | { type: "environment-ready"; requestId: number; summary: EnvironmentSummary; durationMs: number }
  | { type: "environment-failed"; requestId: number; message: string; missingLibraries: RequiredLibrary[] }
  | { type: "project-result"; requestId: number; result: ProjectResult }
  | { type: "project-failed"; requestId: number; message: string };
