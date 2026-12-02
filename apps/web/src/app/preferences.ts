export interface Preferences {
  fontSize: number;
  wordWrap: boolean;
  minimap: boolean;
}

const KEY = "modulus.preferences";
const DEFAULTS: Preferences = { fontSize: 13, wordWrap: false, minimap: false };

export function loadPreferences(): Preferences {
  try {
    const stored = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<Preferences>;
    return {
      fontSize: typeof stored.fontSize === "number" && stored.fontSize >= 10 && stored.fontSize <= 24 ? stored.fontSize : DEFAULTS.fontSize,
      wordWrap: typeof stored.wordWrap === "boolean" ? stored.wordWrap : DEFAULTS.wordWrap,
      minimap: typeof stored.minimap === "boolean" ? stored.minimap : DEFAULTS.minimap,
    };
  } catch {
    return DEFAULTS;
  }
}

export function savePreferences(preferences: Preferences): void {
  // localStorage throws when it is unavailable (some private windows, blocked site data) or full.
  // The new settings still apply for this session; they just aren't remembered.
  try {
    localStorage.setItem(KEY, JSON.stringify(preferences));
  } catch {
    // ignore
  }
}
