const FABRIC_META = "https://meta.fabricmc.net/v2";
const FABRIC_API_METADATA = "https://maven.fabricmc.net/net/fabricmc/fabric-api/fabric-api/maven-metadata.xml";
const VERSION_MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

export const VERIFIED_TARGETS: ReadonlyMap<string, { loader: string; fabricApi: string }> = new Map([
  ["1.21.1", { loader: "0.20.1", fabricApi: "0.116.18+1.21.1" }],
  ["1.21.11", { loader: "0.20.1", fabricApi: "0.141.6+1.21.11" }],
  ["26.1.2", { loader: "0.20.1", fabricApi: "0.155.3+26.1.2" }],
]);

export interface GameVersion {
  version: string;
  stable: boolean;
}

export interface TargetDetails {
  minecraft: string;
  java: number;
  loaders: string[];
  fabricApis: string[];
  verified: boolean;
}

const SUPPORTED_JAVA = new Set([21, 25]);

async function json<T>(url: string): Promise<T> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  return (await response.json()) as T;
}

let fabricApiVersions: Promise<string[]> | null = null;

function allFabricApiVersions(): Promise<string[]> {
  fabricApiVersions ??= fetch(FABRIC_API_METADATA)
    .then((response) => {
      if (!response.ok) throw new Error(`Fabric API metadata: HTTP ${response.status}`);
      return response.text();
    })
    .then((xml) => Array.from(new DOMParser().parseFromString(xml, "application/xml").querySelectorAll("versioning > versions > version"), (node) => node.textContent ?? ""));
  return fabricApiVersions;
}

function compareVersions(a: string, b: string): number {
  const parts = (value: string) => value.split(/[.+-]/).map((part) => (/^\d+$/.test(part) ? Number(part) : part));
  const left = parts(a);
  const right = parts(b);
  for (let index = 0; index < Math.max(left.length, right.length); index++) {
    const x = left[index];
    const y = right[index];
    if (x === y) continue;
    if (x === undefined) return -1;
    if (y === undefined) return 1;
    if (typeof x === "number" && typeof y === "number") return x - y;
    return String(x).localeCompare(String(y));
  }
  return 0;
}

export async function gameVersions(): Promise<GameVersion[]> {
  const versions = await json<{ version: string; stable: boolean }[]>(`${FABRIC_META}/versions/game`);
  return versions.filter((entry) => entry.stable).map((entry) => ({ version: entry.version, stable: entry.stable }));
}

export async function targetDetails(minecraft: string): Promise<TargetDetails> {
  const manifest = await json<{ versions: { id: string; url: string }[] }>(VERSION_MANIFEST);
  const entry = manifest.versions.find((version) => version.id === minecraft);
  if (!entry) throw new Error(`Minecraft ${minecraft} is not in Mojang's version manifest`);
  const [version, loaders, apis] = await Promise.all([
    json<{ javaVersion?: { majorVersion: number } }>(entry.url),
    json<{ loader: { version: string; stable: boolean } }[]>(`${FABRIC_META}/versions/loader/${encodeURIComponent(minecraft)}`),
    allFabricApiVersions(),
  ]);
  const java = version.javaVersion?.majorVersion ?? 0;
  if (!SUPPORTED_JAVA.has(java)) throw new Error(`Minecraft ${minecraft} needs Java ${java}; MODULUS compiles for Java 21 and Java 25`);
  const fabricApis = apis.filter((api) => api.endsWith(`+${minecraft}`)).sort(compareVersions).reverse();
  if (fabricApis.length === 0) throw new Error(`Fabric API has no release for Minecraft ${minecraft}`);
  return {
    minecraft,
    java,
    loaders: loaders.filter((entry) => entry.loader.stable).map((entry) => entry.loader.version),
    fabricApis,
    verified: VERIFIED_TARGETS.has(minecraft),
  };
}
