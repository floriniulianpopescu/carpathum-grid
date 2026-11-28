import { useQueryClient } from "@tanstack/react-query";
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { toast } from "sonner";

import { Api, type Me, type VesselEvent, type WsEvent } from "@/lib/api";
import { LiveSocket, type SocketState } from "@/lib/live-socket";
import { notify } from "@/lib/notify";
import { clearSession, loadSession, rememberLogin, saveSession } from "@/lib/session";

export type Tab = "map" | "reports" | "cases" | "status" | "settings";

type AuthState =
  | { kind: "loading" }
  | { kind: "signedOut"; error?: string }
  | { kind: "signedIn"; api: Api; me: Me; socket: LiveSocket };

type AppCtx = {
  auth: AuthState;
  login: (serverUrl: string, email: string, password: string) => Promise<void>;
  logout: () => Promise<void>;
  tab: Tab;
  setTab: (t: Tab) => void;
  selectedMmsi: number | null;
  selectVessel: (mmsi: number | null) => void;
  selectedReport: string | null;
  openReport: (id: string | null) => void;
  feed: VesselEvent[];
  wsState: SocketState;
};

const Ctx = createContext<AppCtx | null>(null);

export function AppProvider({ children }: { children: ReactNode }) {
  const qc = useQueryClient();
  const [auth, setAuth] = useState<AuthState>({ kind: "loading" });
  const [tab, setTab] = useState<Tab>("map");
  const [selectedMmsi, setSelectedMmsi] = useState<number | null>(null);
  const [selectedReport, setSelectedReport] = useState<string | null>(null);
  const [feed, setFeed] = useState<VesselEvent[]>([]);
  const [wsState, setWsState] = useState<SocketState>("closed");
  const emailRef = useRef("");

  const makeApi = useCallback((serverUrl: string, refreshToken: string | null) => {
    return new Api(serverUrl.replace(/\/+$/, ""), refreshToken, (token) => {
      if (token) void saveSession({ serverUrl, email: emailRef.current, refreshToken: token });
      else void clearSession();
    });
  }, []);

  const start = useCallback(async (api: Api) => {
    const me = await api.me();
    const socket = new LiveSocket(api);
    socket.start();
    setAuth({ kind: "signedIn", api, me, socket });
  }, []);

  // Restore the previous session on launch.
  useEffect(() => {
    void (async () => {
      const s = await loadSession();
      if (!s) return setAuth({ kind: "signedOut" });
      emailRef.current = s.email;
      const api = makeApi(s.serverUrl, s.refreshToken);
      try {
        if (!(await api.refresh())) throw new Error("expired");
        await start(api);
      } catch {
        setAuth({ kind: "signedOut", error: "Your session expired. Please sign in again." });
      }
    })();
  }, [makeApi, start]);

  const login = useCallback(
    async (serverUrl: string, email: string, password: string) => {
      emailRef.current = email;
      const api = makeApi(serverUrl, null);
      await api.login(email, password);
      rememberLogin(serverUrl, email);
      await start(api);
    },
    [makeApi, start],
  );

  const logout = useCallback(async () => {
    if (auth.kind === "signedIn") {
      auth.socket.stop();
      await auth.api.logout();
    }
    await clearSession();
    qc.clear();
    setFeed([]);
    setSelectedMmsi(null);
    setSelectedReport(null);
    setTab("map");
    setAuth({ kind: "signedOut" });
  }, [auth, qc]);

  // Real-time events → caches, feed, toasts and native notifications.
  useEffect(() => {
    if (auth.kind !== "signedIn") return;
    const offState = auth.socket.onState(setWsState);
    const off = auth.socket.on((ev: WsEvent) => {
      switch (ev.type) {
        case "event_classified": {
          const e = ev.data as unknown as VesselEvent;
          if (e.class === "pending") break;
          setFeed((f) => [e, ...f.filter((x) => x.id !== e.id)].slice(0, 50));
          void qc.invalidateQueries({ queryKey: ["events"] });
          if (e.mmsi) void qc.invalidateQueries({ queryKey: ["vessel", e.mmsi] });
          break;
        }
        case "report_ready": {
          void qc.invalidateQueries({ queryKey: ["reports"] });
          void qc.invalidateQueries({ queryKey: ["report", ev.data.id] });
          const verdict = ev.data.verdict ?? "unknown";
          toast.success(`Report ready for MMSI ${ev.data.mmsi}`, {
            description: `Verdict: ${verdict}`,
            action: { label: "Open", onClick: () => (setSelectedReport(ev.data.id), setTab("reports")) },
          });
          void notify("Screening report ready", `MMSI ${ev.data.mmsi}: ${verdict}`);
          break;
        }
        case "tripwire_alert": {
          void qc.invalidateQueries({ queryKey: ["alerts"] });
          void qc.invalidateQueries({ queryKey: ["tripwires"] });
          if (ev.data.event_type === "heartbeat") break;
          toast.warning(`Tripwire ${ev.data.node_id}: ${ev.data.event_type}`, {
            description: `Sound peak ${ev.data.peak_sound} for ${ev.data.duration_s}s`,
          });
          void notify("Tripwire alert", `Node ${ev.data.node_id}: ${ev.data.event_type} (peak ${ev.data.peak_sound})`);
          break;
        }
        case "case_updated":
          void qc.invalidateQueries({ queryKey: ["cases"] });
          break;
        case "radar_check_done":
          void qc.invalidateQueries({ queryKey: ["detections"] });
          break;
      }
    });
    return () => {
      off();
      offState();
    };
  }, [auth, qc]);

  const value = useMemo<AppCtx>(
    () => ({
      auth,
      login,
      logout,
      tab,
      setTab,
      selectedMmsi,
      selectVessel: setSelectedMmsi,
      selectedReport,
      openReport: setSelectedReport,
      feed,
      wsState,
    }),
    [auth, login, logout, tab, selectedMmsi, selectedReport, feed, wsState],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useApp() {
  const c = useContext(Ctx);
  if (!c) throw new Error("useApp outside AppProvider");
  return c;
}

/** For components that only render when signed in. */
export function useSession() {
  const { auth } = useApp();
  if (auth.kind !== "signedIn") throw new Error("not signed in");
  return auth;
}
