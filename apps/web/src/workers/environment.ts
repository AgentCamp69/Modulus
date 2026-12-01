import { EnvironmentBuilder } from "../engine/generated/modulus_engine";
import type { BuildMonitorHost, Engine } from "../engine/generated/modulus_engine";
import type { EnvironmentSummary, EnvironmentTarget, RequiredLibrary } from "../build/protocol";
import { ArtifactCache, keyForUrl, sha1Hex } from "./artifactCache";

const VERSION_MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const FABRIC_META = "https://meta.fabricmc.net/v2";
const PARALLEL_DOWNLOADS = 6;

interface PendingPom {
  coordinate: string;
  urls: string[];
}

interface Download {
  id: string;
  url: string;
  checksumUrl: string | null;
  sha1: string | null;
  sha256: string | null;
}

interface ManifestEntry {
  id: string;
  url: string;
  sha1: string;
}

export class MissingLibrariesError extends Error {
  constructor(readonly missing: RequiredLibrary[]) {
    super(`${missing.length} Minecraft libraries are missing; import a Minecraft "libraries" folder or a Gradle cache`);
  }
}

export interface EnvironmentProgress {
  step: string;
  detail: string;
}

async function fetchBytes(url: string): Promise<Uint8Array<ArrayBuffer> | null> {
  if (!url.startsWith("https://")) throw new Error(`refusing non-HTTPS URL ${url}`);
  const response = await fetch(url);
  if (response.status === 404) return null;
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  return new Uint8Array(await response.arrayBuffer());
}

async function requireBytes(url: string): Promise<Uint8Array<ArrayBuffer>> {
  const bytes = await fetchBytes(url);
  if (!bytes) throw new Error(`${url} was not found`);
  return bytes;
}

async function inParallel<T>(items: T[], limit: number, task: (item: T) => Promise<void>): Promise<void> {
  let next = 0;
  const workers = Array.from({ length: Math.min(limit, items.length) }, async () => {
    while (next < items.length) {
      const item = items[next++];
      if (item !== undefined) await task(item);
    }
  });
  await Promise.all(workers);
}

async function versionJson(minecraft: string): Promise<Uint8Array<ArrayBuffer>> {
  const manifest = JSON.parse(new TextDecoder().decode(await requireBytes(VERSION_MANIFEST))) as { versions: ManifestEntry[] };
  const entry = manifest.versions.find((version) => version.id === minecraft);
  if (!entry) throw new Error(`Minecraft ${minecraft} is not in Mojang's version manifest`);
  const bytes = await requireBytes(entry.url);
  if ((await sha1Hex(bytes)) !== entry.sha1) throw new Error(`${minecraft}.json does not match the manifest SHA-1`);
  return bytes;
}

export async function prepareEnvironment(
  engine: Engine,
  target: EnvironmentTarget,
  libraryFiles: File[],
  monitor: BuildMonitorHost,
  report: (progress: EnvironmentProgress) => void,
): Promise<EnvironmentSummary> {
  const cache = await ArtifactCache.open();
  report({ step: "metadata", detail: `Minecraft ${target.minecraft}` });
  const [version, loaders] = await Promise.all([
    versionJson(target.minecraft),
    requireBytes(`${FABRIC_META}/versions/loader/${encodeURIComponent(target.minecraft)}`),
  ]);
  const selection = { loader: target.loader, fabricApi: target.fabricApi, yarn: target.yarn ?? null };
  const builder = new EnvironmentBuilder(version, loaders, JSON.stringify(selection));
  try {
    report({ step: "libraries", detail: "restoring cached libraries" });
    const required = JSON.parse(builder.missingLibraries()) as RequiredLibrary[];
    for (const library of required) {
      const cached = await cache.read(`sha1-${library.sha1}`);
      if (cached) builder.offerLibrary(cached);
    }
    let imported = 0;
    for (const file of libraryFiles) {
      if (!file.name.endsWith(".jar")) continue;
      const bytes = new Uint8Array(await file.arrayBuffer());
      const accepted = builder.offerLibrary(bytes);
      if (accepted) {
        imported++;
        await cache.write(`sha1-${accepted}`, bytes);
      }
    }
    report({ step: "libraries", detail: `${imported} libraries imported from ${libraryFiles.length} files` });
    const missing = JSON.parse(builder.missingLibraries()) as RequiredLibrary[];
    if (missing.length > 0) throw new MissingLibrariesError(missing);

    for (let round = 0; ; round++) {
      const pending = JSON.parse(builder.pendingPoms()) as PendingPom[];
      if (pending.length === 0) break;
      if (round > 20) throw new Error("Fabric API resolution did not converge");
      report({ step: "resolve", detail: `${pending.length} POMs` });
      await inParallel(pending, PARALLEL_DOWNLOADS, async (pom) => {
        let body: Uint8Array<ArrayBuffer> | null = null;
        for (const url of pom.urls) {
          body = await fetchBytes(url);
          if (body) break;
        }
        builder.providePom(pom.coordinate, body);
      });
    }

    const downloads = JSON.parse(builder.downloads()) as Download[];
    let completed = 0;
    await inParallel(downloads, PARALLEL_DOWNLOADS, async (download) => {
      const key = download.sha1 ? `sha1-${download.sha1}` : await keyForUrl(download.url);
      let bytes = await cache.read(key);
      let checksum: string | null = null;
      if (download.checksumUrl) {
        const checksumKey = await keyForUrl(download.checksumUrl);
        const cachedChecksum = await cache.read(checksumKey);
        checksum = cachedChecksum ? new TextDecoder().decode(cachedChecksum) : new TextDecoder().decode(await requireBytes(download.checksumUrl));
        if (!cachedChecksum) await cache.write(checksumKey, new TextEncoder().encode(checksum));
      }
      const fromCache = bytes !== null;
      bytes ??= await requireBytes(download.url);
      builder.provideDownload(download.id, bytes, checksum);
      if (!fromCache) await cache.write(key, bytes);
      completed++;
      report({ step: "download", detail: `${completed}/${downloads.length} ${download.id}${fromCache ? " (cached)" : ""}` });
    });

    report({ step: "assemble", detail: "remapping Minecraft and Fabric API" });
    const summary = JSON.parse(engine.installEnvironment(builder, monitor)) as EnvironmentSummary;
    return summary;
  } catch (error) {
    builder.free();
    throw error;
  }
}
