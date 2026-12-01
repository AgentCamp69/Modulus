import { useEffect, useRef } from "react";
import type { EnvironmentSummary, ProjectLayout, RequiredLibrary } from "../build/protocol";
import type { BuildRecord } from "../storage/database";
import { formatBytes, formatDuration } from "./services";

export type PanelTab = "problems" | "output" | "dependencies" | "history";

export interface Problem {
  severity: "error" | "warning" | "note";
  message: string;
  path: string | null;
  line: number;
  column: number;
  origin: string;
}

export interface LogLine {
  text: string;
  kind: "info" | "error" | "ok";
}

interface BottomPanelProps {
  tab: PanelTab;
  onTab: (tab: PanelTab) => void;
  problems: Problem[];
  log: LogLine[];
  layout: ProjectLayout | null;
  environment: EnvironmentSummary | null;
  missingLibraries: RequiredLibrary[];
  busy: boolean;
  onImportLibraries: (files: File[]) => void;
  onPrepare: () => void;
  history: BuildRecord[];
  onDownload: (build: BuildRecord) => void;
  onRevealProblem: (problem: Problem) => void;
}

function Dependencies({ layout, environment, missingLibraries, busy, onImportLibraries, onPrepare }: Pick<BottomPanelProps, "layout" | "environment" | "missingLibraries" | "busy" | "onImportLibraries" | "onPrepare">) {
  const folderInput = useRef<HTMLInputElement>(null);
  const filesInput = useRef<HTMLInputElement>(null);
  const pick = (input: HTMLInputElement | null) => input?.click();
  const accept = (list: FileList | null) => {
    const jars = Array.from(list ?? []).filter((file) => file.name.endsWith(".jar"));
    if (jars.length > 0) onImportLibraries(jars);
  };
  const config = layout?.config;
  return (
    <div>
      <dl className="kv">
        <dt>Minecraft</dt>
        <dd>{config ? `${config.minecraft.version} (Java ${config.minecraft.java})` : "—"}</dd>
        <dt>Fabric Loader</dt>
        <dd>{config?.fabric.loader ?? "—"}</dd>
        <dt>Fabric API</dt>
        <dd>{config?.fabric.api ?? "—"}</dd>
        <dt>Environment</dt>
        <dd>{environment ? "prepared, every artifact checksum-verified" : "not prepared in this session"}</dd>
        {environment && (
          <>
            <dt>Mappings</dt>
            <dd>{environment.mappings}</dd>
            <dt>Runtime namespace</dt>
            <dd>{environment.runtimeNamespace}</dd>
            <dt>Minecraft classes</dt>
            <dd>{environment.minecraftClasses.toLocaleString()}</dd>
            <dt>Fabric API modules</dt>
            <dd>{environment.fabricApi.length}</dd>
            <dt>Libraries</dt>
            <dd>{environment.libraries}</dd>
            <dt>Compile classpath</dt>
            <dd>
              {environment.classPath.length} archives, {formatBytes(environment.classpathBytes)}
            </dd>
          </>
        )}
      </dl>
      <div className="panel-section">
        <div style={{ display: "flex", gap: 8 }}>
          <button disabled={busy} onClick={onPrepare}>
            Prepare environment
          </button>
          <button disabled={busy} onClick={() => pick(folderInput.current)}>
            Import libraries folder…
          </button>
          <button disabled={busy} onClick={() => pick(filesInput.current)}>
            Import library JARs…
          </button>
        </div>
        <input
          ref={(element) => {
            folderInput.current = element;
            element?.setAttribute("webkitdirectory", "");
          }}
          type="file"
          multiple
          hidden
          onChange={(event) => {
            accept(event.target.files);
            event.target.value = "";
          }}
        />
        <input
          ref={filesInput}
          type="file"
          accept=".jar"
          multiple
          hidden
          onChange={(event) => {
            accept(event.target.files);
            event.target.value = "";
          }}
        />
        <span className="muted">
          Minecraft's libraries cannot be downloaded by a browser. Select your Minecraft “libraries” folder or a Gradle cache folder; only files whose SHA-1 matches Mojang's published list are used, and they stay on this device.
        </span>
        {missingLibraries.length > 0 && (
          <div className="notice error">
            {missingLibraries.length} libraries are missing:
            <ul className="mono" style={{ margin: "6px 0 0", paddingLeft: 18 }}>
              {missingLibraries.map((library) => (
                <li key={library.sha1}>
                  {library.coordinate} <span className="muted">({library.path})</span>
                </li>
              ))}
            </ul>
          </div>
        )}
        {environment && (
          <details>
            <summary className="muted">Compile classpath</summary>
            <ul className="mono" style={{ fontSize: 12 }}>
              {environment.classPath.map((id) => (
                <li key={id}>{id}</li>
              ))}
            </ul>
          </details>
        )}
      </div>
    </div>
  );
}

export function BottomPanel(props: BottomPanelProps) {
  const { tab, onTab, problems, log, history, onDownload, onRevealProblem } = props;
  const errors = problems.filter((problem) => problem.severity === "error").length;
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (tab === "output" && body.current) body.current.scrollTop = body.current.scrollHeight;
  }, [tab, log.length]);
  const tabs: [PanelTab, string, number | null][] = [
    ["problems", "Problems", problems.length || null],
    ["output", "Build output", null],
    ["dependencies", "Dependencies", props.missingLibraries.length || null],
    ["history", "Build history", history.length || null],
  ];
  return (
    <section className="panel">
      <nav className="panel-tabs" role="tablist">
        {tabs.map(([id, label, count]) => (
          <button key={id} role="tab" aria-selected={tab === id} className={tab === id ? "active" : ""} onClick={() => onTab(id)}>
            {label}
            {count !== null && <span className={`count ${id === "problems" && errors > 0 ? "error-text" : ""}`}>{count}</span>}
          </button>
        ))}
      </nav>
      <div className="panel-body" ref={body}>
        {tab === "problems" &&
          (problems.length === 0 ? (
            <div className="muted" style={{ padding: "4px 14px" }}>
              No problems from the last build.
            </div>
          ) : (
            problems.map((problem, index) => (
              <button key={index} className="problem" disabled={!problem.path} onClick={() => onRevealProblem(problem)}>
                <span className={problem.severity === "error" ? "error-text" : problem.severity === "warning" ? "warn-text" : "muted"}>
                  {problem.severity}
                </span>
                <span>{problem.message}</span>
                <span className="where">{problem.path ? `${problem.path.split("/").pop()}:${problem.line}:${problem.column}` : problem.origin}</span>
              </button>
            ))
          ))}
        {tab === "output" && (
          <pre className="log">
            {log.length === 0 ? "Build output appears here." : log.map((line, index) => (
              <div key={index} className={`line-${line.kind}`}>
                {line.text}
              </div>
            ))}
          </pre>
        )}
        {tab === "dependencies" && <Dependencies {...props} />}
        {tab === "history" &&
          (history.length === 0 ? (
            <div className="muted" style={{ padding: "4px 14px" }}>
              No builds yet.
            </div>
          ) : (
            <table className="history">
              <thead>
                <tr>
                  <th>Started</th>
                  <th>Minecraft</th>
                  <th>Result</th>
                  <th>Duration</th>
                  <th>Problems</th>
                  <th>JAR</th>
                </tr>
              </thead>
              <tbody>
                {history.map((build) => (
                  <tr key={build.id}>
                    <td>{new Date(build.startedAt).toLocaleString()}</td>
                    <td className="mono">{build.minecraft}</td>
                    <td className={build.status === "succeeded" ? "ok-text" : build.status === "failed" ? "error-text" : "muted"}>
                      {build.status}
                      {build.stage ? ` at ${build.stage}` : ""}
                    </td>
                    <td className="mono">{formatDuration(build.durationMs)}</td>
                    <td className="mono">
                      {build.errors} errors, {build.warnings} warnings
                    </td>
                    <td>
                      {build.hasJar ? (
                        <button className="ghost" onClick={() => onDownload(build)}>
                          Download {build.jarSize ? formatBytes(build.jarSize) : ""}
                        </button>
                      ) : (
                        <span className="muted">—</span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          ))}
      </div>
    </section>
  );
}
