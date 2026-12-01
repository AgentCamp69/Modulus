import { ProjectBundle } from "../engine/generated/modulus_engine";
import type { ProjectFile, ProjectLayout, ProjectOperation, ProjectResult } from "../build/protocol";

export function bundleOf(files: ProjectFile[]): ProjectBundle {
  const bundle = new ProjectBundle();
  try {
    for (const file of files) bundle.put(file.path, new Uint8Array(file.bytes));
    return bundle;
  } catch (error) {
    bundle.free();
    throw error;
  }
}

function filesOf(bundle: ProjectBundle): ProjectFile[] {
  return bundle.paths().map((path) => {
    const bytes = bundle.file(path) ?? new Uint8Array();
    return { path, bytes: bytes.slice().buffer };
  });
}

function withBundle<T>(bundle: ProjectBundle, use: (bundle: ProjectBundle) => T): T {
  try {
    return use(bundle);
  } finally {
    bundle.free();
  }
}

export function runProjectOperation(operation: ProjectOperation): ProjectResult {
  switch (operation.kind) {
    case "template":
      return withBundle(ProjectBundle.fromTemplate(JSON.stringify(operation.config)), (bundle) => ({
        files: filesOf(bundle),
        archive: null,
        layout: JSON.parse(bundle.analyze()) as ProjectLayout,
      }));
    case "import":
      return withBundle(ProjectBundle.fromArchive(new Uint8Array(operation.archive)), (bundle) => ({
        files: filesOf(bundle),
        archive: null,
        layout: JSON.parse(bundle.analyze()) as ProjectLayout,
      }));
    case "export":
      return withBundle(bundleOf(operation.files), (bundle) => ({ files: null, archive: bundle.toArchive().slice().buffer, layout: null }));
    case "retarget":
      return withBundle(bundleOf(operation.files), (bundle) => {
        bundle.retarget(JSON.stringify(operation.target));
        return { files: filesOf(bundle), archive: null, layout: JSON.parse(bundle.analyze()) as ProjectLayout };
      });
    case "analyze":
      return withBundle(bundleOf(operation.files), (bundle) => ({ files: null, archive: null, layout: JSON.parse(bundle.analyze()) as ProjectLayout }));
  }
}

export function transferablesOf(result: ProjectResult): ArrayBuffer[] {
  return [...(result.files ?? []).map((file) => file.bytes), ...(result.archive ? [result.archive] : [])];
}
