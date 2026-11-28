import type { EventClass, EventKind, RiskLevel, Verdict } from "./api";

/** Hex versions of the --status-* CSS colours, for MapLibre paint. */
export const VERDICT_HEX: Record<Verdict, string> = {
  normal: "#3b8fc4",
  jammed: "#e3a008",
  dark: "#9b5de5",
  suspicious: "#e5484d",
};

export const VERDICT_LABEL: Record<Verdict, string> = {
  normal: "Normal",
  jammed: "Jammed (victim)",
  dark: "Dark",
  suspicious: "Suspicious (liar)",
};

export const CLASS_LABEL: Record<EventClass, string> = {
  pending: "Pending",
  jammed: "Jammed",
  suspicious: "Suspicious",
  inconclusive: "Inconclusive",
};

export const CLASS_HEX: Record<EventClass, string> = {
  pending: "#8b8d98",
  jammed: VERDICT_HEX.jammed,
  suspicious: VERDICT_HEX.suspicious,
  inconclusive: "#8b8d98",
};

export const KIND_LABEL: Record<EventKind, string> = {
  gap: "AIS gap",
  jump: "Position jump",
  freeze: "Frozen position",
  radar_dark: "Dark radar target",
  radar_mismatch: "Radar mismatch",
};

export const RISK_LABEL: Record<RiskLevel, string> = { low: "Low", medium: "Medium", high: "High", critical: "Critical" };

const rtf = new Intl.RelativeTimeFormat("en", { numeric: "auto" });

export function timeAgo(iso: string | null | undefined): string {
  if (!iso) return "—";
  const s = (new Date(iso).getTime() - Date.now()) / 1000;
  const abs = Math.abs(s);
  if (abs < 60) return rtf.format(Math.round(s), "second");
  if (abs < 3600) return rtf.format(Math.round(s / 60), "minute");
  if (abs < 86400) return rtf.format(Math.round(s / 3600), "hour");
  return rtf.format(Math.round(s / 86400), "day");
}

const dtf = new Intl.DateTimeFormat("en-GB", { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" });
export const fmtTime = (iso: string | null | undefined) => (iso ? `${dtf.format(new Date(iso))} UTC` : "—");

export const fmtNum = (n: number | null | undefined, digits = 0) =>
  n === null || n === undefined ? "—" : n.toLocaleString("en", { maximumFractionDigits: digits });

export const daysAgoIso = (days: number) => new Date(Date.now() - days * 86_400_000).toISOString();
