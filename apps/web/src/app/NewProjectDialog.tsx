import { useEffect, useMemo, useState } from "react";
import type { ProjectConfig } from "../build/protocol";
import type { ProjectRecord } from "../storage/database";
import { Dialog } from "../ui/Dialog";
import { VERIFIED_TARGETS, gameVersions, targetDetails } from "../versions/fabricVersions";
import type { GameVersion, TargetDetails } from "../versions/fabricVersions";
import { errorMessage, useServices } from "./services";

interface NewProjectDialogProps {
  onCancel: () => void;
  onCreated: (project: ProjectRecord) => void;
}

function modIdFrom(name: string): string {
  const id = name.toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^[^a-z]+/, "").replace(/_+$/, "").slice(0, 64);
  return id.length >= 2 ? id : "my_mod";
}

const MOD_ID = /^[a-z][a-z0-9-_]{1,63}$/;
const PACKAGE = /^[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z_][A-Za-z0-9_]*)*$/;
// Reserved words can't be package segments ("com.example.class" doesn't compile).
const JAVA_RESERVED = new Set([
  "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue",
  "default", "do", "double", "else", "enum", "extends", "final", "finally", "float", "for", "goto", "if",
  "implements", "import", "instanceof", "int", "interface", "long", "native", "new", "package", "private",
  "protected", "public", "return", "short", "static", "strictfp", "super", "switch", "synchronized", "this",
  "throw", "throws", "transient", "try", "void", "volatile", "while", "true", "false", "null", "_",
]);

function validPackage(name: string): boolean {
  return PACKAGE.test(name) && name.split(".").every((segment) => !JAVA_RESERVED.has(segment));
}

function packageSegment(modId: string): string {
  const segment = modId.replace(/[^a-z0-9_]/g, "_");
  return JAVA_RESERVED.has(segment) ? `${segment}_mod` : segment;
}

export function NewProjectDialog({ onCancel, onCreated }: NewProjectDialogProps) {
  const { client, store } = useServices();
  const [name, setName] = useState("My Mod");
  const [modId, setModId] = useState<string | null>(null);
  const [packageName, setPackageName] = useState<string | null>(null);
  const [versions, setVersions] = useState<GameVersion[]>([]);
  const [minecraft, setMinecraft] = useState("1.21.11");
  const [details, setDetails] = useState<TargetDetails | null>(null);
  const [loader, setLoader] = useState("");
  const [fabricApi, setFabricApi] = useState("");
  const [loading, setLoading] = useState(true);
  const [problem, setProblem] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);

  const effectiveModId = modId ?? modIdFrom(name);
  const effectivePackage = packageName ?? `com.example.${packageSegment(effectiveModId)}`;

  useEffect(() => {
    gameVersions()
      .then(setVersions)
      .catch((error: unknown) => setProblem(`Could not load Minecraft versions from Fabric Meta: ${errorMessage(error)}`));
  }, []);

  useEffect(() => {
    let current = true;
    setLoading(true);
    setDetails(null);
    setProblem(null);
    targetDetails(minecraft)
      .then((loaded) => {
        if (!current) return;
        const verified = VERIFIED_TARGETS.get(minecraft);
        setDetails(loaded);
        setLoader(verified && loaded.loaders.includes(verified.loader) ? verified.loader : (loaded.loaders[0] ?? ""));
        setFabricApi(verified && loaded.fabricApis.includes(verified.fabricApi) ? verified.fabricApi : (loaded.fabricApis[0] ?? ""));
      })
      .catch((error: unknown) => current && setProblem(errorMessage(error)))
      .finally(() => current && setLoading(false));
    return () => {
      current = false;
    };
  }, [minecraft]);

  const orderedVersions = useMemo(() => {
    const verified = versions.filter((entry) => VERIFIED_TARGETS.has(entry.version));
    return [...verified, ...versions.filter((entry) => !VERIFIED_TARGETS.has(entry.version))];
  }, [versions]);

  const validation =
    name.trim() === "" ? "Enter a project name." :
    !MOD_ID.test(effectiveModId) ? "The mod ID must be 2–64 characters: lowercase letters, digits, - and _, starting with a letter." :
    !validPackage(effectivePackage) ? "The package must be a valid Java package name, such as com.example.mymod, with no Java keywords in it." :
    !details || !loader || !fabricApi ? "Choose a supported Minecraft version." :
    null;

  const create = async () => {
    if (validation || !details) return;
    setCreating(true);
    setProblem(null);
    const config: ProjectConfig = {
      project: { name: name.trim(), mod_id: effectiveModId, version: "1.0.0", package: effectivePackage },
      minecraft: { version: minecraft, java: details.java },
      fabric: { loader, api: fabricApi },
      layout: { sources: "src/main/java", resources: "src/main/resources" },
    };
    try {
      const result = await client.project({ kind: "template", config });
      if (!result.files || !result.layout) throw new Error("the template could not be generated");
      onCreated(await store.create(result.files, result.layout));
    } catch (error) {
      setProblem(errorMessage(error));
      setCreating(false);
    }
  };

  return (
    <Dialog
      title="New Fabric project"
      onClose={onCancel}
      footer={
        <>
          <button onClick={onCancel}>Cancel</button>
          <button className="primary" disabled={validation !== null || creating} onClick={() => void create()}>
            {creating ? "Creating…" : "Create project"}
          </button>
        </>
      }
    >
      <div className="grid">
        <label className="full">
          Project name
          <input value={name} onChange={(event) => setName(event.target.value)} autoFocus />
        </label>
        <label>
          Mod ID
          <input className="mono" value={effectiveModId} onChange={(event) => setModId(event.target.value)} />
        </label>
        <label>
          Package
          <input className="mono" value={effectivePackage} onChange={(event) => setPackageName(event.target.value)} />
        </label>
        <label>
          Minecraft
          <select value={minecraft} onChange={(event) => setMinecraft(event.target.value)}>
            {orderedVersions.length === 0 && <option value={minecraft}>{minecraft}</option>}
            {orderedVersions.map((entry) => (
              <option key={entry.version} value={entry.version}>
                {entry.version}
                {VERIFIED_TARGETS.has(entry.version) ? "  · verified" : ""}
              </option>
            ))}
          </select>
        </label>
        <label>
          Java target
          <input className="mono" readOnly value={details ? `Java ${details.java} (from Mojang metadata)` : loading ? "…" : "—"} />
        </label>
        <label>
          Fabric Loader
          <select value={loader} disabled={!details} onChange={(event) => setLoader(event.target.value)}>
            {details?.loaders.map((version) => (
              <option key={version}>{version}</option>
            ))}
          </select>
        </label>
        <label>
          Fabric API
          <select value={fabricApi} disabled={!details} onChange={(event) => setFabricApi(event.target.value)}>
            {details?.fabricApis.map((version) => (
              <option key={version}>{version}</option>
            ))}
          </select>
        </label>
      </div>
      {details && !details.verified && (
        <div className="notice">Minecraft {minecraft} has not been through MODULUS's load tests. Builds are validated, but treat results as untested.</div>
      )}
      {problem && <div className="notice error">{problem}</div>}
      {validation && !problem && !loading && <div className="notice">{validation}</div>}
    </Dialog>
  );
}
