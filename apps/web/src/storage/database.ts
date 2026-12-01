import type { BuildStatus } from "../build/summary";

export interface ProjectRecord {
  id: string;
  name: string;
  modId: string;
  minecraft: string;
  java: number;
  createdAt: number;
  updatedAt: number;
}

export interface BuildRecord {
  id: string;
  projectId: string;
  startedAt: number;
  durationMs: number;
  status: BuildStatus;
  stage: string | null;
  message: string | null;
  errors: number;
  warnings: number;
  jarSize: number | null;
  minecraft: string;
  hasJar: boolean;
}

const DATABASE = "modulus";
const VERSION = 1;

function promised<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error("IndexedDB request failed"));
  });
}

function completed(transaction: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve();
    transaction.onerror = () => reject(transaction.error ?? new Error("IndexedDB transaction failed"));
    transaction.onabort = () => reject(transaction.error ?? new Error("IndexedDB transaction aborted"));
  });
}

export class Database {
  private constructor(private readonly db: IDBDatabase) {}

  static open(): Promise<Database> {
    return new Promise((resolve, reject) => {
      const request = indexedDB.open(DATABASE, VERSION);
      request.onupgradeneeded = () => {
        const db = request.result;
        db.createObjectStore("projects", { keyPath: "id" });
        db.createObjectStore("builds", { keyPath: "id" }).createIndex("projectId", "projectId");
      };
      request.onsuccess = () => resolve(new Database(request.result));
      request.onerror = () => reject(request.error ?? new Error("cannot open IndexedDB"));
    });
  }

  async projects(): Promise<ProjectRecord[]> {
    const records = await promised(this.db.transaction("projects").objectStore("projects").getAll() as IDBRequest<ProjectRecord[]>);
    return records.sort((a, b) => b.updatedAt - a.updatedAt);
  }

  async project(id: string): Promise<ProjectRecord | null> {
    const record = await promised(this.db.transaction("projects").objectStore("projects").get(id) as IDBRequest<ProjectRecord | undefined>);
    return record ?? null;
  }

  async putProject(record: ProjectRecord): Promise<void> {
    const transaction = this.db.transaction("projects", "readwrite");
    transaction.objectStore("projects").put(record);
    await completed(transaction);
  }

  async deleteProject(id: string): Promise<string[]> {
    const builds = await this.builds(id);
    const transaction = this.db.transaction(["projects", "builds"], "readwrite");
    transaction.objectStore("projects").delete(id);
    for (const build of builds) transaction.objectStore("builds").delete(build.id);
    await completed(transaction);
    return builds.map((build) => build.id);
  }

  async builds(projectId: string): Promise<BuildRecord[]> {
    const index = this.db.transaction("builds").objectStore("builds").index("projectId");
    const records = await promised(index.getAll(projectId) as IDBRequest<BuildRecord[]>);
    return records.sort((a, b) => b.startedAt - a.startedAt);
  }

  async putBuild(record: BuildRecord): Promise<void> {
    const transaction = this.db.transaction("builds", "readwrite");
    transaction.objectStore("builds").put(record);
    await completed(transaction);
  }
}
