import type { components } from "./api-types";

type S = components["schemas"];
export type Vessel = S["Vessel"];
export type LivePosition = S["LivePosition"];
export type VesselEvent = Omit<S["VesselEvent"], "details"> & { details: Record<string, unknown> };
export type VesselHistory = S["VesselHistory"];
export type TrackPoint = S["TrackPoint"];
export type Report = S["Report"];
export type RadarCheck = S["RadarCheck"];
export type Case = S["Case"];
export type CaseStatus = S["CaseStatus"];
export type Tripwire = S["Tripwire"];
export type TripwireAlert = S["TripwireAlert"];
export type InterferenceLayer = S["InterferenceLayer"];
export type Status = S["Status"];
export type SimulationState = S["SimulationState"];
export type Me = S["Me"];
export type TokenResponse = S["TokenResponse"];
export type Verdict = S["Verdict"];
export type RiskLevel = S["RiskLevel"];
export type EventClass = S["EventClass"];
export type EventKind = S["EventKind"];
export type Outcome = S["Outcome"];
export type UserDto = S["UserDto"];
export type WsEvent = S["WsEvent"];
export type VesselDetail = Vessel & { live?: LivePosition | null };
export type DetectionAt = S["RadarDetection"] & { acquired_at: string };
export type BBox = [minLon: number, minLat: number, maxLon: number, maxLat: number];

export const DEFAULT_SERVER = "https://carpathum.raudev.fyi";

export class ApiError extends Error {
  constructor(
    public status: number,
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

type Query = Record<string, string | number | boolean | undefined | null>;

/**
 * Thin typed client for the Carpathum Grid API.
 * Access tokens live in memory only; the rotating refresh token is handed to
 * `onRefreshToken` so the caller can persist it (Rust side, 0600 file).
 */
export class Api {
  private access: string | null = null;
  private refreshing: Promise<boolean> | null = null;

  constructor(
    public readonly baseUrl: string,
    private refreshToken: string | null,
    private onRefreshToken: (token: string | null) => void,
  ) {}

  get accessToken() {
    return this.access;
  }

  get wsUrl() {
    return `${this.baseUrl.replace(/^http/, "ws")}/v1/ws`;
  }

  async login(email: string, password: string): Promise<TokenResponse> {
    const t = await this.raw<TokenResponse>("POST", "/v1/auth/login", { body: { email, password }, auth: false });
    this.setTokens(t);
    return t;
  }

  /** Rotate the refresh token. Concurrent callers share one request. */
  refresh(): Promise<boolean> {
    if (!this.refreshToken) return Promise.resolve(false);
    this.refreshing ??= this.raw<TokenResponse>("POST", "/v1/auth/refresh", {
      body: { refresh_token: this.refreshToken },
      auth: false,
    })
      .then((t) => {
        this.setTokens(t);
        return true;
      })
      .catch((e) => {
        if (e instanceof ApiError && e.status === 401) {
          this.refreshToken = null;
          this.onRefreshToken(null);
        }
        return false;
      })
      .finally(() => {
        this.refreshing = null;
      });
    return this.refreshing;
  }

  async logout() {
    try {
      await this.req("POST", "/v1/auth/logout");
    } catch {
      /* best effort */
    }
    this.access = null;
    this.refreshToken = null;
    this.onRefreshToken(null);
  }

  private setTokens(t: TokenResponse) {
    this.access = t.access_token;
    this.refreshToken = t.refresh_token;
    this.onRefreshToken(t.refresh_token);
  }

  private async raw<T>(method: string, path: string, opts: { query?: Query; body?: unknown; auth?: boolean } = {}): Promise<T> {
    const url = new URL(this.baseUrl + path);
    for (const [k, v] of Object.entries(opts.query ?? {})) {
      if (v !== undefined && v !== null && v !== "") url.searchParams.set(k, String(v));
    }
    const headers: Record<string, string> = { accept: "application/json" };
    if (opts.body !== undefined) headers["content-type"] = "application/json";
    if (opts.auth !== false && this.access) headers.authorization = `Bearer ${this.access}`;
    let res: Response;
    try {
      res = await fetch(url, { method, headers, body: opts.body === undefined ? undefined : JSON.stringify(opts.body) });
    } catch {
      throw new ApiError(0, "network", `Cannot reach ${this.baseUrl}. Check the server address and your connection.`);
    }
    if (res.status === 204) return undefined as T;
    const text = await res.text();
    const data = text ? JSON.parse(text) : undefined;
    if (!res.ok) {
      const err = data?.error;
      throw new ApiError(res.status, err?.code ?? "http", err?.message ?? `HTTP ${res.status}`);
    }
    return data as T;
  }

  /** Authenticated request; refreshes once on 401. */
  async req<T>(method: string, path: string, opts: { query?: Query; body?: unknown } = {}): Promise<T> {
    if (!this.access) await this.refresh();
    try {
      return await this.raw<T>(method, path, opts);
    } catch (e) {
      if (e instanceof ApiError && e.status === 401 && (await this.refresh())) {
        return this.raw<T>(method, path, opts);
      }
      throw e;
    }
  }

  // ───────── endpoints ─────────
  me = () => this.req<Me>("GET", "/v1/auth/me");
  status = () => this.req<Status>("GET", "/v1/status");
  live = (maxAgeMin = 60) => this.req<LivePosition[]>("GET", "/v1/map/live", { query: { max_age_min: maxAgeMin } });
  events = (q: { from?: string; to?: string; kind?: EventKind; class?: EventClass; bbox?: string; limit?: number }) =>
    this.req<VesselEvent[]>("GET", "/v1/events", { query: q });
  interference = () => this.req<InterferenceLayer>("GET", "/v1/interference");
  detections = (q: { from?: string; unmatched?: boolean }) => this.req<DetectionAt[]>("GET", "/v1/radar/detections", { query: q });
  radarCheck = (id: string) => this.req<RadarCheck>("GET", `/v1/radar/checks/${id}`);

  searchVessels = (q: string) => this.req<Vessel[]>("GET", "/v1/vessels", { query: { q, limit: 10 } });
  vessel = (mmsi: number) => this.req<VesselDetail>("GET", `/v1/vessels/${mmsi}`);
  track = (mmsi: number, from: string, maxPoints = 3000) =>
    this.req<TrackPoint[]>("GET", `/v1/vessels/${mmsi}/track`, { query: { from, max_points: maxPoints } });
  vesselEvents = (mmsi: number, from?: string) => this.req<VesselEvent[]>("GET", `/v1/vessels/${mmsi}/events`, { query: { from } });
  history = (mmsi: number) => this.req<VesselHistory>("GET", `/v1/vessels/${mmsi}/history`);

  createReport = (mmsi: number, from: string) => this.req<Report>("POST", "/v1/reports", { body: { mmsi, from } });
  reports = () => this.req<Report[]>("GET", "/v1/reports", { query: { limit: 200 } });
  report = (id: string) => this.req<Report>("GET", `/v1/reports/${id}`);
  reportOutcome = (id: string, outcome: Outcome, note?: string) =>
    this.req<Report>("POST", `/v1/reports/${id}/outcome`, { body: { outcome, note: note || null } });

  cases = () => this.req<Case[]>("GET", "/v1/cases", { query: { limit: 200 } });
  updateCase = (id: string, body: { status?: CaseStatus; assigned_to?: string | null }) =>
    this.req<Case>("PATCH", `/v1/cases/${id}`, { body });
  caseOutcome = (id: string, outcome: Outcome, note?: string) =>
    this.req<Case>("POST", `/v1/cases/${id}/outcome`, { body: { outcome, note: note || null } });
  tripwires = () => this.req<Tripwire[]>("GET", "/v1/tripwires");
  alerts = () => this.req<TripwireAlert[]>("GET", "/v1/tripwires/alerts", { query: { limit: 200 } });
  tripwireSimulation = () => this.req<SimulationState>("GET", "/v1/tripwires/simulation");
  setTripwireSimulation = (enabled: boolean) => this.req<SimulationState>("PUT", "/v1/tripwires/simulation", { body: { enabled } });
  users = () => this.req<UserDto[]>("GET", "/v1/users");
}
