import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { EnvironmentError } from "../build/BuildClient";
import type { EnvironmentSummary, ProjectFile, ProjectLayout, RequiredLibrary } from "../build/protocol";
import type { BuildSummary } from "../build/summary";
import { DocumentSet, isTextFile } from "../editor/documents";
import { monaco } from "../editor/monaco";
import type { BuildRecord, ProjectRecord } from "../storage/database";
import type { ProjectFiles } from "../storage/projectFiles";
import { ConfirmDialog, PromptDialog } from "../ui/Dialog";
import { VERIFIED_TARGETS, targetDetails } from "../versions/fabricVersions";
import { BottomPanel } from "./BottomPanel";
import type { LogLine, PanelTab, Problem } from "./BottomPanel";
import { EditorPane } from "./EditorPane";
import type { Reveal } from "./EditorPane";
import { loadPreferences, savePreferences } from "./preferences";
import { isJavaIdentifier } from "./java";
import { SettingsDialog } from "./SettingsDialog";
import { Sidebar } from "./Sidebar";
import type { SearchHit } from "./Sidebar";
import { TopBar } from "./TopBar";
import { downloadBytes, errorMessage, formatBytes, formatDuration, useServices } from "./services";

interface WorkspaceProps {
  initial: ProjectRecord;
  onClose: () => void;
}

interface Activity {
  kind: "prepare" | "build";
  id: number | null;
  label: string;
  progress: number | null;
}

type DialogState =
  | { kind: "new-file" }
  | { kind: "rename"; path: string }
  | { kind: "delete"; path: string }
  | { kind: "settings" };

const encoder = new TextEncoder();
const decoder = new TextDecoder();
const PROJECT_PATH = /^(?!\/)(?!.*\/\/)(?!.*(^|\/)\.\.?(\/|$))[^\\:*?"<>|]+$/;

function targetKey(layout: ProjectLayout): string {
  const { minecraft, fabric } = layout.config;
  return [minecraft.version, fabric.loader, fabric.api, minecraft.yarn ?? ""].join("|");
}

function problemsFrom(summary: BuildSummary, layout: ProjectLayout): Problem[] {
  const sources = layout.config.layout.sources;
  const resources = layout.config.layout.resources;
  const problems: Problem[] = summary.diagnostics.map((diagnostic) => ({
    severity: diagnostic.severity,
    message: diagnostic.message,
    path: diagnostic.file ? `${sources}/${diagnostic.file}` : null,
    line: diagnostic.line ?? 1,
    column: diagnostic.column ?? 1,
    origin: "javac",
  }));
  for (const finding of summary.findings) {
    const inMetadata = finding.location.startsWith("fabric.mod.json");
    problems.push({
      severity: finding.severity,
      message: `${finding.location}: ${finding.message}`,
      path: inMetadata ? `${resources}/fabric.mod.json` : null,
      line: 1,
      column: 1,
      origin: "validation",
    });
  }
  if (summary.status === "failed" && problems.every((problem) => problem.severity !== "error") && summary.message) {
    problems.push({ severity: "error", message: summary.message, path: null, line: 0, column: 0, origin: summary.stage ?? "build" });
  }
  return problems;
}

function markersFrom(problems: Problem[]): Map<string, monaco.editor.IMarkerData[]> {
  const markers = new Map<string, monaco.editor.IMarkerData[]>();
  for (const problem of problems) {
    if (!problem.path || problem.origin !== "javac") continue;
    const list = markers.get(problem.path) ?? [];
    list.push({
      severity: problem.severity === "error" ? monaco.MarkerSeverity.Error : problem.severity === "warning" ? monaco.MarkerSeverity.Warning : monaco.MarkerSeverity.Info,
      message: problem.message,
      startLineNumber: problem.line,
      startColumn: problem.column,
      endLineNumber: problem.line,
      endColumn: problem.column + 1,
    });
    markers.set(problem.path, list);
  }
  return markers;
}

export function Workspace({ initial, onClose }: WorkspaceProps) {
  const { client, store } = useServices();
  const [project, setProject] = useState(initial);
  const [paths, setPaths] = useState<string[]>([]);
  const [layout, setLayout] = useState<ProjectLayout | null>(null);
  const [tabs, setTabs] = useState<string[]>([]);
  const [active, setActive] = useState<string | null>(null);
  const [model, setModel] = useState<monaco.editor.ITextModel | null>(null);
  const [dirty, setDirty] = useState<ReadonlySet<string>>(new Set());
  const [reveal, setReveal] = useState<Reveal | null>(null);
  const [panel, setPanel] = useState<PanelTab>("output");
  const [problems, setProblems] = useState<Problem[]>([]);
  const [log, setLog] = useState<LogLine[]>([]);
  const [environment, setEnvironment] = useState<EnvironmentSummary | null>(null);
  const [preparedKey, setPreparedKey] = useState<string | null>(null);
  const [missing, setMissing] = useState<RequiredLibrary[]>([]);
  const [activity, setActivity] = useState<Activity | null>(null);
  const [history, setHistory] = useState<BuildRecord[]>([]);
  const [status, setStatus] = useState("Ready");
  const [dialog, setDialog] = useState<DialogState | null>(null);
  const [preferences, setPreferences] = useState(loadPreferences);
  const storage = useRef<ProjectFiles | null>(null);
  const documents = useRef<DocumentSet | null>(null);
  const markers = useRef(new Map<string, monaco.editor.IMarkerData[]>());
  const revealSerial = useRef(0);

  const append = useCallback((text: string, kind: LogLine["kind"] = "info") => {
    const stamp = new Date().toLocaleTimeString([], { hour: "numeric", minute: "2-digit", second: "2-digit" });
    setLog((lines) => [...lines.slice(-800), { text: `${stamp}  ${text}`, kind }]);
  }, []);

  const readAll = useCallback(async (): Promise<ProjectFile[]> => store.readAll(project.id), [store, project.id]);

  // File dialogs close before their work runs, so a failure (for example a file where a folder already
  // exists) would vanish silently. Report it in the output log instead.
  const fileAction = (what: string, path: string, action: () => Promise<void>) => {
    action().catch((error: unknown) => append(`Couldn't ${what} ${path}: ${errorMessage(error)}`, "error"));
  };

  const analyze = useCallback(async (): Promise<ProjectLayout | null> => {
    try {
      const result = await client.project({ kind: "analyze", files: await readAll() });
      setLayout(result.layout);
      return result.layout;
    } catch (error) {
      setLayout(null);
      setProblems([{ severity: "error", message: errorMessage(error), path: "modulus.toml", line: 1, column: 1, origin: "project" }]);
      setPanel("problems");
      return null;
    }
  }, [client, readAll]);

  const refreshPaths = useCallback(async () => {
    if (storage.current) setPaths(await storage.current.list());
  }, []);

  const openFile = useCallback(async (path: string, position?: { line: number; column: number }) => {
    const set = documents.current;
    if (!set) return;
    if (!isTextFile(path)) {
      append(`${path} is a binary file and cannot be edited here.`, "error");
      return;
    }
    try {
      const opened = await set.open(path);
      monaco.editor.setModelMarkers(opened, "modulus", markers.current.get(path) ?? []);
      setTabs((current) => (current.includes(path) ? current : [...current, path]));
      setActive(path);
      setModel(opened);
      if (position) {
        revealSerial.current += 1;
        setReveal({ path, line: position.line, column: position.column, serial: revealSerial.current });
      }
    } catch (error) {
      append(errorMessage(error), "error");
    }
  }, [append]);

  useEffect(() => {
    let disposed = false;
    void (async () => {
      const files = await store.files(project.id);
      if (disposed) return;
      storage.current = files;
      documents.current = new DocumentSet(project.id, files, setDirty);
      await refreshPaths();
      const loaded = await analyze();
      setHistory(await store.builds(project.id));
      const first = loaded?.sources[0];
      if (first && !disposed) await openFile(first);
    })();
    return () => {
      disposed = true;
      documents.current?.dispose();
      documents.current = null;
    };
  }, [store, project.id, analyze, refreshPaths, openFile]);

  const saveActive = useCallback(async () => {
    if (active && documents.current) {
      await documents.current.save(active);
      await store.touch(project.id);
      if (active === "modulus.toml" || active.endsWith("fabric.mod.json")) await analyze();
    }
  }, [active, store, project.id, analyze]);

  const saveAll = useCallback(async () => {
    const saved = (await documents.current?.saveAll()) ?? 0;
    if (saved > 0) await store.touch(project.id);
    return saved;
  }, [store, project.id]);

  const prepare = useCallback(async (current: ProjectLayout, libraryFiles: File[]): Promise<boolean> => {
    const key = targetKey(current);
    if (preparedKey === key && libraryFiles.length === 0) return true;
    const { minecraft, fabric } = current.config;
    setActivity({ kind: "prepare", id: null, label: "Preparing environment", progress: null });
    setStatus(`Preparing Minecraft ${minecraft.version}…`);
    append(`Preparing Minecraft ${minecraft.version} with Fabric Loader ${fabric.loader} and Fabric API ${fabric.api}`);
    try {
      const target = { minecraft: minecraft.version, loader: fabric.loader, fabricApi: fabric.api, ...(minecraft.yarn ? { yarn: minecraft.yarn } : {}) };
      const { summary, durationMs } = await client.prepareEnvironment(
        target,
        libraryFiles,
        (step, detail) => {
          append(`${step}: ${detail}`);
          setStatus(`${step}: ${detail}`);
        },
        (id) => setActivity((activity) => (activity ? { ...activity, id } : activity)),
      );
      setEnvironment(summary);
      setPreparedKey(key);
      setMissing([]);
      setStatus(`Environment ready · Minecraft ${minecraft.version}`);
      append(`Environment ready in ${formatDuration(durationMs)}: ${summary.minecraftClasses.toLocaleString()} Minecraft classes, ${summary.fabricApi.length} Fabric API modules, ${summary.libraries} libraries (${formatBytes(summary.classpathBytes)})`, "ok");
      return true;
    } catch (error) {
      if (error instanceof EnvironmentError && error.missingLibraries.length > 0) {
        setMissing(error.missingLibraries);
        setPanel("dependencies");
        append(`${error.missingLibraries.length} Minecraft libraries are missing. Import your Minecraft libraries folder in the Dependencies tab.`, "error");
      } else {
        append(`Environment preparation failed: ${errorMessage(error)}`, "error");
        setPanel("output");
      }
      setEnvironment(null);
      setPreparedKey(null);
      setStatus("Environment not ready");
      return false;
    } finally {
      setActivity(null);
    }
  }, [client, preparedKey, append]);

  const build = useCallback(async () => {
    if (activity) return;
    setPanel("output");
    await saveAll();
    const current = await analyze();
    if (!current) return;
    if (!(await prepare(current, []))) return;
    const files = await readAll();
    const startedAt = Date.now();
    setActivity({ kind: "build", id: null, label: "Building", progress: 0 });
    setStatus("Building…");
    append(`Building ${current.config.project.mod_id} for Minecraft ${current.config.minecraft.version} (Java ${current.config.minecraft.java})`);
    try {
      const started = await client.buildProject(files, (progress) => {
        setActivity((activity) => (activity ? { ...activity, progress: (progress.index + 1) / progress.count } : activity));
        setStatus(`${progress.stage} (${progress.index + 1}/${progress.count})`);
        append(`stage ${progress.index + 1}/${progress.count}: ${progress.stage}`);
      });
      setActivity((activity) => (activity ? { ...activity, id: started.buildId } : activity));
      const result = await started.result;
      const found = problemsFrom(result.summary, current);
      setProblems(found);
      markers.current = markersFrom(found);
      documents.current?.setMarkers(markers.current);
      const record = await store.recordBuild(project.id, current.config.minecraft.version, startedAt, result.durationMs, result.summary, result.jar);
      setHistory(await store.builds(project.id));
      if (result.summary.status === "succeeded") {
        setStatus(`Built ${formatBytes(record.jarSize ?? 0)} in ${formatDuration(result.durationMs)}`);
        append(`Build succeeded in ${formatDuration(result.durationMs)}: ${result.summary.classes.length} classes, JAR ${formatBytes(result.summary.jarSize ?? 0)}, validation passed`, "ok");
      } else if (result.summary.status === "cancelled") {
        setStatus("Build cancelled");
        append(result.summary.message ?? "Build cancelled");
      } else {
        const errors = found.filter((problem) => problem.severity === "error").length;
        setStatus(`Build failed at ${result.summary.stage ?? "?"}: ${errors} ${errors === 1 ? "error" : "errors"}`);
        append(`Build failed at ${result.summary.stage}: ${result.summary.message}`, "error");
        setPanel("problems");
      }
    } catch (error) {
      setStatus("Build failed");
      append(`Build failed: ${errorMessage(error)}`, "error");
    } finally {
      setActivity(null);
    }
  }, [activity, saveAll, analyze, prepare, readAll, client, store, project.id, append]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === "b") {
        event.preventDefault();
        void build();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [build]);

  const cancel = () => {
    if (!activity || activity.id === null) return;
    append("Cancelling…");
    if (activity.kind === "build") client.cancel(activity.id);
    else client.cancelEnvironment(activity.id);
  };

  const importLibraries = async (libraryFiles: File[]) => {
    const current = layout ?? (await analyze());
    if (!current) return;
    append(`Checking ${libraryFiles.length} selected JAR files against Mojang's checksums`);
    setPreparedKey(null);
    await prepare(current, libraryFiles);
  };

  const changeVersion = async (version: string) => {
    if (!layout || version === layout.config.minecraft.version) return;
    setStatus(`Loading Minecraft ${version} metadata…`);
    try {
      const details = await targetDetails(version);
      const verified = VERIFIED_TARGETS.get(version);
      const loader = verified && details.loaders.includes(verified.loader) ? verified.loader : details.loaders[0];
      const fabricApi = verified && details.fabricApis.includes(verified.fabricApi) ? verified.fabricApi : details.fabricApis[0];
      if (!loader || !fabricApi) throw new Error(`no Fabric release for Minecraft ${version}`);
      await saveAll();
      const result = await client.project({ kind: "retarget", files: await readAll(), target: { minecraft: version, java: details.java, loader, fabricApi, yarn: null } });
      const before = new Map((await readAll()).map((file) => [file.path, decoder.decode(file.bytes)]));
      for (const file of result.files ?? []) {
        const text = decoder.decode(file.bytes);
        if (before.get(file.path) === text) continue;
        await storage.current?.write(file.path, new Uint8Array(file.bytes));
        documents.current?.replace(file.path, text);
        append(`Updated ${file.path}`);
      }
      setProject(await store.touch(project.id, { minecraft: version, java: details.java }));
      await analyze();
      setEnvironment(null);
      setPreparedKey(null);
      setStatus(`Minecraft ${version}, Java ${details.java}, Fabric Loader ${loader}, Fabric API ${fabricApi}`);
      append(`Retargeted to Minecraft ${version} (Java ${details.java})${details.verified ? "" : "; this version has not been load-tested"}`, "ok");
    } catch (error) {
      setStatus("Version change failed");
      append(`Could not switch to Minecraft ${version}: ${errorMessage(error)}`, "error");
    }
  };

  const search = async (query: string): Promise<SearchHit[]> => {
    const needle = query.toLowerCase();
    const hits: SearchHit[] = [];
    for (const path of paths) {
      if (hits.length >= 300) break;
      if (path.toLowerCase().includes(needle)) hits.push({ path, line: 1, column: 1, preview: path });
      if (!isTextFile(path)) continue;
      const text = documents.current?.text(path) ?? decoder.decode((await storage.current?.read(path)) ?? new Uint8Array());
      text.split("\n").forEach((line, index) => {
        const column = line.toLowerCase().indexOf(needle);
        if (column >= 0 && hits.length < 300) hits.push({ path, line: index + 1, column: column + 1, preview: line.trim().slice(0, 120) });
      });
    }
    return hits;
  };

  const closeTab = async (path: string, save: boolean) => {
    if (save && dirty.has(path)) await documents.current?.save(path);
    documents.current?.close(path);
    const next = tabs.filter((tab) => tab !== path);
    setTabs(next);
    if (active === path) {
      const fallback = next[next.length - 1] ?? null;
      setActive(fallback);
      setModel(fallback ? (documents.current?.model(fallback) ?? null) : null);
    }
  };

  const exportProject = async () => {
    await saveAll();
    try {
      const result = await client.project({ kind: "export", files: await readAll() });
      if (result.archive) downloadBytes(new Uint8Array(result.archive), `${project.modId}.zip`, "application/zip");
    } catch (error) {
      append(`Export failed: ${errorMessage(error)}`, "error");
    }
  };

  const downloadBuild = async (build: BuildRecord) => {
    const jar = await store.jar(project.id, build.id);
    if (!jar) {
      append("That JAR is no longer stored; rebuild to download it.", "error");
      return;
    }
    downloadBytes(jar, `${layout?.config.project.mod_id ?? project.modId}-${layout?.config.project.version ?? "build"}+mc${build.minecraft}.jar`, "application/java-archive");
  };

  const versions = useMemo(() => {
    const list = [...VERIFIED_TARGETS.keys()];
    const current = layout?.config.minecraft.version;
    return current && !list.includes(current) ? [current, ...list] : list;
  }, [layout]);
  const latestBuild = history[0];

  // A new .java file in the source folder gets a class stub, so its name and folders must be valid Java names.
  const javaFileProblem = (value: string) => {
    const sources = layout ? `${layout.config.layout.sources}/` : null;
    if (!sources || !value.startsWith(sources) || !value.endsWith(".java")) return null;
    const parts = value.slice(sources.length, -".java".length).split("/");
    const name = parts.pop() ?? "";
    if (!isJavaIdentifier(name)) return `${name || "(empty)"} isn't a valid Java class name. Use letters, digits and _, starting with a letter.`;
    const bad = parts.find((part) => !isJavaIdentifier(part));
    return bad === undefined ? null : `The folder ${bad} isn't a valid Java package name.`;
  };

  const pathProblem = (value: string, original?: string) =>
    !PROJECT_PATH.test(value) ? "Use a relative path such as src/main/java/com/example/Thing.java." :
    value !== original && paths.includes(value) ? "A file with that path already exists." : null;

  return (
    <div className="workspace">
      <TopBar
        projectName={project.name}
        minecraft={layout?.config.minecraft.version ?? project.minecraft}
        versions={versions}
        status={status}
        progress={activity?.progress ?? null}
        busy={activity !== null}
        canDownload={latestBuild?.status === "succeeded" && latestBuild.hasJar}
        onHome={() => void saveAll().then(onClose)}
        onVersion={(version) => void changeVersion(version)}
        onBuild={() => void build()}
        onCancel={cancel}
        onDownload={() => latestBuild && void downloadBuild(latestBuild)}
        onSettings={() => setDialog({ kind: "settings" })}
      />
      <div className="body">
        <Sidebar
          paths={paths}
          layout={layout}
          active={active}
          dirty={dirty}
          onOpen={(path) => void openFile(path)}
          onCreate={() => setDialog({ kind: "new-file" })}
          onRename={(path) => setDialog({ kind: "rename", path })}
          onDelete={(path) => setDialog({ kind: "delete", path })}
          onSearch={search}
          onReveal={(hit) => void openFile(hit.path, { line: hit.line, column: hit.column })}
          onShowDependencies={() => setPanel("dependencies")}
          onExport={() => void exportProject()}
        />
        <main className="main">
          <EditorPane
            tabs={tabs}
            active={active}
            dirty={dirty}
            model={model}
            preferences={preferences}
            reveal={reveal}
            onSelect={(path) => void openFile(path)}
            onClose={(path) => void closeTab(path, true)}
            onSave={() => void saveActive()}
          />
          <BottomPanel
            tab={panel}
            onTab={setPanel}
            problems={problems}
            log={log}
            layout={layout}
            environment={environment}
            missingLibraries={missing}
            busy={activity !== null}
            onImportLibraries={(files) => void importLibraries(files)}
            onPrepare={() => layout && void prepare(layout, [])}
            history={history}
            onDownload={(build) => void downloadBuild(build)}
            onRevealProblem={(problem) => problem.path && void openFile(problem.path, { line: problem.line, column: problem.column })}
          />
        </main>
      </div>

      {dialog?.kind === "settings" && (
        <SettingsDialog
          preferences={preferences}
          onChange={(next) => {
            setPreferences(next);
            savePreferences(next);
          }}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === "new-file" && (
        <PromptDialog
          title="New file"
          label="Path inside the project"
          initial={layout ? `${layout.config.layout.sources}/${layout.config.project.package.replaceAll(".", "/")}/NewClass.java` : "src/main/java/NewClass.java"}
          confirmLabel="Create"
          validate={(value) => pathProblem(value) ?? javaFileProblem(value)}
          onCancel={() => setDialog(null)}
          onConfirm={(path) => fileAction("create", path, async () => {
            setDialog(null);
            const sources = layout ? `${layout.config.layout.sources}/` : null;
            let text = "";
            if (sources && path.startsWith(sources) && path.endsWith(".java")) {
              const relative = path.slice(sources.length, -".java".length).split("/");
              const name = relative.pop() ?? "NewClass";
              text = `${relative.length ? `package ${relative.join(".")};\n\n` : ""}public class ${name} {\n}\n`;
            }
            await storage.current?.write(path, encoder.encode(text));
            await store.touch(project.id);
            await refreshPaths();
            await openFile(path);
          })}
        />
      )}
      {dialog?.kind === "rename" && (
        <PromptDialog
          title="Rename file"
          label="New path"
          initial={dialog.path}
          confirmLabel="Rename"
          validate={(value) => (value === dialog.path ? "Enter a different path." : pathProblem(value, dialog.path))}
          onCancel={() => setDialog(null)}
          onConfirm={(to) => fileAction("rename", dialog.path, async () => {
            const from = dialog.path;
            setDialog(null);
            const text = documents.current?.text(from);
            const bytes = text !== null && text !== undefined ? encoder.encode(text) : await storage.current?.read(from);
            if (!bytes || !storage.current) return;
            await storage.current.write(to, bytes);
            await storage.current.remove(from);
            documents.current?.rename(from, to);
            setTabs((current) => current.map((tab) => (tab === from ? to : tab)));
            if (active === from) {
              setActive(to);
              setModel(documents.current?.model(to) ?? null);
            }
            await store.touch(project.id);
            await refreshPaths();
            if (from === "modulus.toml" || to === "modulus.toml") await analyze();
          })}
        />
      )}
      {dialog?.kind === "delete" && (
        <ConfirmDialog
          title="Delete file"
          message={`Delete ${dialog.path}? This cannot be undone.`}
          confirmLabel="Delete"
          onCancel={() => setDialog(null)}
          onConfirm={() => fileAction("delete", dialog.path, async () => {
            const path = dialog.path;
            setDialog(null);
            if (tabs.includes(path)) await closeTab(path, false);
            await storage.current?.remove(path);
            await store.touch(project.id);
            await refreshPaths();
          })}
        />
      )}
    </div>
  );
}
