import { useEffect, useState } from "react";
import { ProjectStore } from "../storage/projectStore";
import type { StorageUsage } from "../storage/projectStore";
import { Dialog } from "../ui/Dialog";
import type { Preferences } from "./preferences";
import { errorMessage, formatBytes } from "./services";

interface SettingsDialogProps {
  preferences: Preferences;
  onChange: (preferences: Preferences) => void;
  onClose: () => void;
}

export function SettingsDialog({ preferences, onChange, onClose }: SettingsDialogProps) {
  const [usage, setUsage] = useState<StorageUsage | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const refresh = () => void ProjectStore.usage().then(setUsage);
  useEffect(refresh, []);

  const clearDependencyCache = async () => {
    try {
      const root = await navigator.storage.getDirectory();
      await root.removeEntry("modulus-artifacts", { recursive: true });
      setMessage("Dependency cache cleared. The next build downloads artifacts again and needs the library folder re-imported.");
    } catch (error) {
      setMessage(error instanceof DOMException && error.name === "NotFoundError" ? "The dependency cache is already empty." : errorMessage(error));
    }
    refresh();
  };

  const persist = async () => {
    const granted = await navigator.storage.persist();
    setMessage(granted ? "The browser will keep MODULUS storage unless you clear it." : "The browser declined persistent storage.");
    refresh();
  };

  return (
    <Dialog title="Settings" onClose={onClose} footer={<button onClick={onClose}>Done</button>}>
      <div className="grid">
        <label>
          Editor font size
          <input
            type="number"
            min={10}
            max={24}
            value={preferences.fontSize}
            onChange={(event) => onChange({ ...preferences, fontSize: Math.min(24, Math.max(10, Number(event.target.value) || 13)) })}
          />
        </label>
        <label>
          Theme
          <select value="dark" disabled>
            <option value="dark">Dark (monochrome)</option>
          </select>
        </label>
        <label style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <input type="checkbox" style={{ width: "auto" }} checked={preferences.wordWrap} onChange={(event) => onChange({ ...preferences, wordWrap: event.target.checked })} />
          Word wrap
        </label>
        <label style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <input type="checkbox" style={{ width: "auto" }} checked={preferences.minimap} onChange={(event) => onChange({ ...preferences, minimap: event.target.checked })} />
          Minimap
        </label>
      </div>
      <div>
        <h3 className="section-title">Storage</h3>
        <p className="mono muted" style={{ margin: "0 0 8px" }}>
          {usage ? `${formatBytes(usage.usedBytes)} used of ${formatBytes(usage.quotaBytes)}${usage.persisted ? " · persistent" : ""}` : "…"}
        </p>
        <div style={{ display: "flex", gap: 8 }}>
          <button onClick={() => void persist()}>Keep storage persistent</button>
          <button className="danger" onClick={() => void clearDependencyCache()}>
            Clear dependency cache
          </button>
        </div>
      </div>
      {message && <div className="notice">{message}</div>}
    </Dialog>
  );
}
