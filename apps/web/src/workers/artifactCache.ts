const CACHE_DIRECTORY = "modulus-artifacts";

async function hex(data: BufferSource, algorithm: "SHA-1" | "SHA-256"): Promise<string> {
  const digest = new Uint8Array(await crypto.subtle.digest(algorithm, data));
  return Array.from(digest, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export function sha1Hex(data: BufferSource): Promise<string> {
  return hex(data, "SHA-1");
}

export async function keyForUrl(url: string): Promise<string> {
  return `url-${await hex(new TextEncoder().encode(url), "SHA-256")}`;
}

export class ArtifactCache {
  private constructor(private readonly directory: FileSystemDirectoryHandle | null) {}

  static async open(): Promise<ArtifactCache> {
    try {
      const root = await navigator.storage.getDirectory();
      return new ArtifactCache(await root.getDirectoryHandle(CACHE_DIRECTORY, { create: true }));
    } catch {
      return new ArtifactCache(null);
    }
  }

  get available(): boolean {
    return this.directory !== null;
  }

  async read(key: string): Promise<Uint8Array<ArrayBuffer> | null> {
    if (!this.directory) return null;
    try {
      const handle = await this.directory.getFileHandle(key);
      return new Uint8Array(await (await handle.getFile()).arrayBuffer());
    } catch {
      return null;
    }
  }

  async write(key: string, bytes: Uint8Array): Promise<void> {
    if (!this.directory) return;
    const handle = await this.directory.getFileHandle(key, { create: true });
    const writable = await handle.createWritable();
    await writable.write(new Uint8Array(bytes));
    await writable.close();
  }
}
