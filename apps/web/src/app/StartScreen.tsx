import { useCallback, useEffect, useRef, useState } from "react";
import type { ProjectRecord } from "../storage/database";
import { ProjectStore } from "../storage/projectStore";
import type { StorageUsage } from "../storage/projectStore";
import { ConfirmDialog, PromptDialog } from "../ui/Dialog";
import { NewProjectDialog } from "./NewProjectDialog";
import { errorMessage, formatBytes, useServices } from "./services";

interface StartScreenProps {
  onOpen: (project: ProjectRecord) => void;
}

export function StartScreen({ onOpen }: StartScreenProps) {
  const { client, store } = useServices();
  const [projects, setProjects] = useState<ProjectRecord[] | null>(null);
  const [usage, setUsage] = useState<StorageUsage | null>(null);
  const [creating, setCreating] = useState(false);
  const [renaming, setRenaming] = useState<ProjectRecord | null>(null);
  const [deleting, setDeleting] = useState<ProjectRecord | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const importInput = useRef<HTMLInputElement>(null);

  const refresh = useCallback(async () => {
    setProjects(await store.projects());
    setUsage(await ProjectStore.usage());
  }, [store]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const importArchive = async (file: File) => {
    setProblem(null);
    try {
      const result = await client.project({ kind: "import", archive: await file.arrayBuffer() });
      if (!result.files || !result.layout) throw new Error("the archive did not contain a project");
      onOpen(await store.create(result.files, result.layout));
    } catch (error) {
      setProblem(`Import failed: ${errorMessage(error)}`);
    }
  };

  return (
    <div className="start">
      <header>
        <div>
          <h1 className="wordmark">MODULUS</h1>
          <p className="tagline">Fabric mods, compiled in your browser.</p>
        </div>
        <div className="actions">
          <button onClick={() => importInput.current?.click()}>Import ZIP</button>
          <button className="primary" onClick={() => setCreating(true)}>
            New project
          </button>
          <input
            ref={importInput}
            type="file"
            accept=".zip,application/zip"
            hidden
            onChange={(event) => {
              const file = event.target.files?.[0];
              event.target.value = "";
              if (file) void importArchive(file);
            }}
          />
        </div>
      </header>

      {problem && <div className="notice error">{problem}</div>}

      <section>
        <h2 className="section-title">Projects</h2>
        {projects === null ? (
          <div className="empty">Loading…</div>
        ) : projects.length === 0 ? (
          <div className="empty">No projects yet. Create one or import a project ZIP.</div>
        ) : (
          <div className="project-list">
            {projects.map((project) => (
              <div className="project-row" key={project.id}>
                <button className="open" onClick={() => onOpen(project)}>
                  <div>{project.name}</div>
                  <div className="meta mono">
                    {project.modId} · Minecraft {project.minecraft} · Java {project.java} · edited {new Date(project.updatedAt).toLocaleString()}
                  </div>
                </button>
                <button className="ghost" onClick={() => setRenaming(project)}>
                  Rename
                </button>
                <button className="ghost" onClick={() => setDeleting(project)}>
                  Delete
                </button>
              </div>
            ))}
          </div>
        )}
      </section>

      {usage && (
        <section className="muted">
          <h2 className="section-title">Local storage</h2>
          <span className="mono">
            {formatBytes(usage.usedBytes)} used of {formatBytes(usage.quotaBytes)} available
            {usage.persisted ? " · persistent" : " · may be cleared by the browser under storage pressure"}
          </span>
        </section>
      )}

      {creating && (
        <NewProjectDialog
          onCancel={() => setCreating(false)}
          onCreated={(project) => {
            setCreating(false);
            onOpen(project);
          }}
        />
      )}
      {renaming && (
        <PromptDialog
          title="Rename project"
          label="Project name"
          initial={renaming.name}
          confirmLabel="Rename"
          validate={(value) => (value.trim() === "" || value.length > 100 ? "Use 1 to 100 characters." : null)}
          onCancel={() => setRenaming(null)}
          onConfirm={async (name) => {
            const project = renaming;
            setRenaming(null);
            await store.touch(project.id, { name: name.trim() });
            await refresh();
          }}
        />
      )}
      {deleting && (
        <ConfirmDialog
          title="Delete project"
          message={`Delete “${deleting.name}” and all of its files and build history from this browser? This cannot be undone.`}
          confirmLabel="Delete project"
          onCancel={() => setDeleting(null)}
          onConfirm={async () => {
            const project = deleting;
            setDeleting(null);
            await store.remove(project.id);
            await refresh();
          }}
        />
      )}
    </div>
  );
}
