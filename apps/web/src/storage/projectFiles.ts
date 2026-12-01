const PROJECTS = "projects";
const FILES = "files";
const BUILDS = "builds";

async function projectsRoot(): Promise<FileSystemDirectoryHandle> {
  const root = await navigator.storage.getDirectory();
  return root.getDirectoryHandle(PROJECTS, { create: true });
}

function segments(path: string): string[] {
  const parts = path.split("/");
  if (parts.some((part) => part === "" || part === "." || part === "..")) throw new Error(`invalid project path ${path}`);
  return parts;
}

async function directory(base: FileSystemDirectoryHandle, parts: string[], create: boolean): Promise<FileSystemDirectoryHandle> {
  let current = base;
  for (const part of parts) current = await current.getDirectoryHandle(part, { create });
  return current;
}

async function writeHandle(handle: FileSystemFileHandle, bytes: Uint8Array): Promise<void> {
  const writable = await handle.createWritable();
  try {
    await writable.write(new Uint8Array(bytes));
    await writable.close();
  } catch (error) {
    await writable.abort().catch(() => undefined);
    throw error;
  }
}

export class ProjectFiles {
  private constructor(private readonly root: FileSystemDirectoryHandle) {}

  static async open(projectId: string, create: boolean): Promise<ProjectFiles> {
    const projects = await projectsRoot();
    return new ProjectFiles(await projects.getDirectoryHandle(projectId, { create }));
  }

  static async projectIds(): Promise<string[]> {
    const ids: string[] = [];
    for await (const [name, handle] of (await projectsRoot()).entries()) {
      if (handle.kind === "directory") ids.push(name);
    }
    return ids;
  }

  static async remove(projectId: string): Promise<void> {
    await (await projectsRoot()).removeEntry(projectId, { recursive: true }).catch((error: unknown) => {
      if (!(error instanceof DOMException && error.name === "NotFoundError")) throw error;
    });
  }

  async write(path: string, bytes: Uint8Array): Promise<void> {
    const parts = segments(path);
    const name = parts.pop() ?? path;
    const parent = await directory(await this.files(true), parts, true);
    await writeHandle(await parent.getFileHandle(name, { create: true }), bytes);
  }

  async read(path: string): Promise<Uint8Array<ArrayBuffer>> {
    const parts = segments(path);
    const name = parts.pop() ?? path;
    const parent = await directory(await this.files(false), parts, false);
    const file = await (await parent.getFileHandle(name)).getFile();
    return new Uint8Array(await file.arrayBuffer());
  }

  async remove(path: string): Promise<void> {
    const parts = segments(path);
    const name = parts.pop() ?? path;
    const parent = await directory(await this.files(false), parts, false);
    await parent.removeEntry(name);
  }

  async list(): Promise<string[]> {
    const paths: string[] = [];
    const walk = async (handle: FileSystemDirectoryHandle, prefix: string): Promise<void> => {
      for await (const [name, entry] of handle.entries()) {
        const path = prefix ? `${prefix}/${name}` : name;
        if (entry.kind === "directory") await walk(entry as FileSystemDirectoryHandle, path);
        else paths.push(path);
      }
    };
    await walk(await this.files(true), "");
    return paths.sort();
  }

  async writeJar(buildId: string, bytes: Uint8Array): Promise<void> {
    const builds = await this.root.getDirectoryHandle(BUILDS, { create: true });
    await writeHandle(await builds.getFileHandle(`${buildId}.jar`, { create: true }), bytes);
  }

  async readJar(buildId: string): Promise<Uint8Array<ArrayBuffer> | null> {
    try {
      const builds = await this.root.getDirectoryHandle(BUILDS);
      return new Uint8Array(await (await (await builds.getFileHandle(`${buildId}.jar`)).getFile()).arrayBuffer());
    } catch {
      return null;
    }
  }

  async removeJar(buildId: string): Promise<void> {
    const builds = await this.root.getDirectoryHandle(BUILDS, { create: true });
    await builds.removeEntry(`${buildId}.jar`).catch(() => undefined);
  }

  private files(create: boolean): Promise<FileSystemDirectoryHandle> {
    return this.root.getDirectoryHandle(FILES, { create });
  }
}
