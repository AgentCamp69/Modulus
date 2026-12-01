interface TopBarProps {
  projectName: string;
  minecraft: string;
  versions: string[];
  status: string;
  progress: number | null;
  busy: boolean;
  canDownload: boolean;
  onHome: () => void;
  onVersion: (version: string) => void;
  onBuild: () => void;
  onCancel: () => void;
  onDownload: () => void;
  onSettings: () => void;
}

export function TopBar(props: TopBarProps) {
  const { projectName, minecraft, versions, status, progress, busy, canDownload } = props;
  return (
    <header>
      <div className="topbar">
        <button className="ghost wordmark" title="Back to projects" onClick={props.onHome}>
          MODULUS
        </button>
        <span className="project-name">{projectName}</span>
        <label style={{ display: "flex", alignItems: "center", gap: 6 }}>
          <span>Minecraft</span>
          <select aria-label="Minecraft version" value={minecraft} disabled={busy} onChange={(event) => props.onVersion(event.target.value)}>
            {versions.map((version) => (
              <option key={version}>{version}</option>
            ))}
          </select>
        </label>
        <span className="spacer" />
        <span className="status" role="status" aria-live="polite">
          {status}
        </span>
        {busy ? (
          <button onClick={props.onCancel}>Cancel</button>
        ) : (
          <button className="primary" onClick={props.onBuild} title="Save all files and build (Ctrl+Shift+B)">
            Build
          </button>
        )}
        <button disabled={!canDownload || busy} onClick={props.onDownload}>
          Download JAR
        </button>
        <button className="ghost" title="Settings" onClick={props.onSettings}>
          Settings
        </button>
      </div>
      <div className="progress" aria-hidden="true">
        <div style={{ width: progress === null ? "0%" : `${Math.round(progress * 100)}%` }} />
      </div>
    </header>
  );
}
