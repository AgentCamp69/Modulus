import type { ProjectFile, ProjectLayout } from "../build/protocol";
import type { BuildSummary } from "../build/summary";
import { Database } from "./database";
import type { BuildRecord, ProjectRecord } from "./database";
import { ProjectFiles } from "./projectFiles";

const KEPT_JARS = 5;

export interface StorageUsage {
  usedBytes: number;
  quotaBytes: number;
  persisted: boolean;
}

export class ProjectStore {
  private constructor(private readonly database: Database) {}

  static async open(): Promise<ProjectStore> {
    const store = new ProjectStore(await Database.open());
    await store.removeOrphans();
    return store;
  }

  private async removeOrphans(): Promise<void> {
    const known = new Set((await this.database.projects()).map((project) => project.id));
    for (const id of await ProjectFiles.projectIds()) {
      if (!known.has(id)) await ProjectFiles.remove(id);
    }
  }

  projects(): Promise<ProjectRecord[]> {
    return this.database.projects();
  }

  async create(files: ProjectFile[], layout: ProjectLayout): Promise<ProjectRecord> {
    const id = crypto.randomUUID();
    const storage = await ProjectFiles.open(id, true);
    try {
      for (const file of files) await storage.write(file.path, new Uint8Array(file.bytes));
    } catch (error) {
      await ProjectFiles.remove(id);
      throw error;
    }
    const now = Date.now();
    const record: ProjectRecord = {
      id,
      name: layout.config.project.name,
      modId: layout.config.project.mod_id,
      minecraft: layout.config.minecraft.version,
      java: layout.config.minecraft.java,
      createdAt: now,
      updatedAt: now,
    };
    await this.database.putProject(record);
    return record;
  }

  async files(projectId: string): Promise<ProjectFiles> {
    if (!(await this.database.project(projectId))) throw new Error("project not found");
    return ProjectFiles.open(projectId, false);
  }

  async readAll(projectId: string): Promise<ProjectFile[]> {
    const storage = await this.files(projectId);
    const paths = await storage.list();
    return Promise.all(paths.map(async (path) => ({ path, bytes: (await storage.read(path)).buffer })));
  }

  async touch(projectId: string, changes: Partial<Pick<ProjectRecord, "name" | "modId" | "minecraft" | "java">> = {}): Promise<ProjectRecord> {
    const record = await this.database.project(projectId);
    if (!record) throw new Error("project not found");
    const updated = { ...record, ...changes, updatedAt: Date.now() };
    await this.database.putProject(updated);
    return updated;
  }

  async remove(projectId: string): Promise<void> {
    await this.database.deleteProject(projectId);
    await ProjectFiles.remove(projectId);
  }

  builds(projectId: string): Promise<BuildRecord[]> {
    return this.database.builds(projectId);
  }

  async recordBuild(projectId: string, minecraft: string, startedAt: number, durationMs: number, summary: BuildSummary, jar: Uint8Array | null): Promise<BuildRecord> {
    const record: BuildRecord = {
      id: crypto.randomUUID(),
      projectId,
      startedAt,
      durationMs,
      status: summary.status,
      stage: summary.stage,
      message: summary.message,
      errors: summary.diagnostics.filter((d) => d.severity === "error").length + summary.findings.filter((f) => f.severity === "error").length,
      warnings: summary.diagnostics.filter((d) => d.severity === "warning").length + summary.findings.filter((f) => f.severity === "warning").length,
      jarSize: summary.jarSize,
      minecraft,
      hasJar: jar !== null,
    };
    const storage = await this.files(projectId);
    if (jar) await storage.writeJar(record.id, jar);
    await this.database.putBuild(record);
    const withJars = (await this.database.builds(projectId)).filter((build) => build.hasJar);
    for (const stale of withJars.slice(KEPT_JARS)) {
      await storage.removeJar(stale.id);
      await this.database.putBuild({ ...stale, hasJar: false });
    }
    return record;
  }

  async jar(projectId: string, buildId: string): Promise<Uint8Array<ArrayBuffer> | null> {
    return (await this.files(projectId)).readJar(buildId);
  }

  static async usage(): Promise<StorageUsage> {
    const estimate = await navigator.storage.estimate();
    const persisted = navigator.storage.persisted ? await navigator.storage.persisted() : false;
    return { usedBytes: estimate.usage ?? 0, quotaBytes: estimate.quota ?? 0, persisted };
  }
}
