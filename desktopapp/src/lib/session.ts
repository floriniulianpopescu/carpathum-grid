import { invoke, isTauri } from "@tauri-apps/api/core";

/** What survives an app restart (never the password). */
export type Session = { serverUrl: string; email: string; refreshToken: string };

const KEY = "carpathum.session";

// In the Tauri app the Rust side stores it in a 0600 file in the app data dir;
// in a plain browser (vite dev without Tauri) we fall back to localStorage.
export async function loadSession(): Promise<Session | null> {
  if (isTauri()) return (await invoke<Session | null>("load_session").catch(() => null)) ?? null;
  try {
    const raw = localStorage.getItem(KEY);
    return raw ? (JSON.parse(raw) as Session) : null;
  } catch {
    return null;
  }
}

export async function saveSession(s: Session) {
  if (isTauri()) return invoke("save_session", { session: s }).catch(() => undefined);
  try {
    localStorage.setItem(KEY, JSON.stringify(s));
  } catch {
    /* storage unavailable */
  }
}

export async function clearSession() {
  if (isTauri()) return invoke("clear_session").catch(() => undefined);
  try {
    localStorage.removeItem(KEY);
  } catch {
    /* storage unavailable */
  }
}

/** Last used server/email, to prefill the login form even after logout. */
export function lastLogin(): { serverUrl?: string; email?: string } {
  try {
    return JSON.parse(localStorage.getItem("carpathum.lastLogin") ?? "{}");
  } catch {
    return {};
  }
}

export function rememberLogin(serverUrl: string, email: string) {
  try {
    localStorage.setItem("carpathum.lastLogin", JSON.stringify({ serverUrl, email }));
  } catch {
    /* ignore */
  }
}
