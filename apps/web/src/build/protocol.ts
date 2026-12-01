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
  | { type: "prepare-environment"; requestId: number; target: EnvironmentTarget; libraryFiles: File[] };

export type WorkerEvent =
  | { type: "ready"; releases: JavaRelease[] }
  | { type: "classpath-stored"; id: string }
  | { type: "stage"; buildId: number; stage: string; index: number; count: number }
  | { type: "finished"; buildId: number; summary: BuildSummary; jar: ArrayBuffer | null; durationMs: number }
  | { type: "failure"; buildId: number | null; message: string }
  | { type: "environment-progress"; requestId: number; step: string; detail: string }
  | { type: "environment-ready"; requestId: number; summary: EnvironmentSummary; durationMs: number }
  | { type: "environment-failed"; requestId: number; message: string; missingLibraries: RequiredLibrary[] };
