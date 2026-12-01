import { useEffect, useState } from "react";
import { BuildClient } from "../build/BuildClient";
import { ProjectStore } from "../storage/projectStore";
import type { ProjectRecord } from "../storage/database";
import { ServicesContext, errorMessage } from "./services";
import type { Services } from "./services";
import { StartScreen } from "./StartScreen";
import { Workspace } from "./Workspace";

const TOOLCHAIN = {
  compilerModule: "/toolchain/modulus-javac.wasm",
  compilerRuntime: "/toolchain/modulus-javac.wasm-runtime.js",
  platforms: { 21: "/toolchain/jdk21-platform.zip", 25: "/toolchain/jdk25-platform.zip" },
} as const;

export function App() {
  const [services, setServices] = useState<Services | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [project, setProject] = useState<ProjectRecord | null>(null);

  useEffect(() => {
    let client: BuildClient | null = null;
    ProjectStore.open()
      .then((store) => {
        client = new BuildClient({ ...TOOLCHAIN, platforms: { ...TOOLCHAIN.platforms } });
        void client.start().catch((error: unknown) => setFailure(`The compiler could not start: ${errorMessage(error)}`));
        setServices({ client, store });
      })
      .catch((error: unknown) => setFailure(`Local storage is unavailable: ${errorMessage(error)}`));
    return () => client?.dispose();
  }, []);

  if (failure) {
    return (
      <div className="start">
        <span className="wordmark">MODULUS</span>
        <div className="notice error">{failure}</div>
      </div>
    );
  }
  if (!services) return <div className="start muted">Opening local storage…</div>;
  return (
    <ServicesContext.Provider value={services}>
      {project ? (
        <Workspace key={project.id} initial={project} onClose={() => setProject(null)} />
      ) : (
        <StartScreen onOpen={setProject} />
      )}
    </ServicesContext.Provider>
  );
}
