import type { Api, BBox, WsEvent } from "./api";

export type SocketState = "connecting" | "open" | "closed";
type Listener = (e: WsEvent) => void;

/**
 * One WebSocket to `/v1/ws`, reconnecting with backoff. Authenticates with a
 * fresh access token on every (re)connect.
 */
export class LiveSocket {
  private ws: WebSocket | null = null;
  private listeners = new Set<Listener>();
  private stateListeners = new Set<(s: SocketState) => void>();
  private retry = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private stopped = false;
  private positions: { enabled: boolean; bbox?: BBox } = { enabled: true };
  state: SocketState = "closed";

  constructor(private api: Api) {}

  start() {
    this.stopped = false;
    void this.connect();
  }

  stop() {
    this.stopped = true;
    if (this.timer) clearTimeout(this.timer);
    this.ws?.close();
    this.ws = null;
    this.setState("closed");
  }

  on(l: Listener) {
    this.listeners.add(l);
    return () => void this.listeners.delete(l);
  }

  onState(l: (s: SocketState) => void) {
    this.stateListeners.add(l);
    return () => void this.stateListeners.delete(l);
  }

  subscribePositions(enabled: boolean, bbox?: BBox) {
    this.positions = { enabled, bbox };
    this.send({ op: "subscribe", positions: enabled, bbox: bbox ?? null });
  }

  private send(msg: unknown) {
    if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify(msg));
  }

  private setState(s: SocketState) {
    this.state = s;
    this.stateListeners.forEach((l) => l(s));
  }

  private async connect() {
    if (this.stopped) return;
    this.setState("connecting");
    // Access tokens are short-lived: always get a fresh one first.
    await this.api.refresh();
    const token = this.api.accessToken;
    if (!token || this.stopped) return this.schedule();
    const ws = new WebSocket(`${this.api.wsUrl}?token=${encodeURIComponent(token)}`);
    this.ws = ws;
    ws.onopen = () => {
      this.retry = 0;
      this.setState("open");
      this.subscribePositions(this.positions.enabled, this.positions.bbox);
    };
    ws.onmessage = (m) => {
      try {
        const ev = JSON.parse(String(m.data)) as WsEvent;
        this.listeners.forEach((l) => l(ev));
      } catch {
        /* ignore malformed */
      }
    };
    ws.onclose = () => {
      if (this.ws === ws) this.ws = null;
      this.setState("closed");
      this.schedule();
    };
    ws.onerror = () => ws.close();
  }

  private schedule() {
    if (this.stopped) return;
    const delay = Math.min(30_000, 1000 * 2 ** this.retry++);
    this.timer = setTimeout(() => void this.connect(), delay);
  }
}
