import { Badge } from "@/components/ui/badge";
import type { EventClass, RiskLevel, Verdict } from "@/lib/api";
import { CLASS_LABEL, RISK_LABEL, VERDICT_LABEL } from "@/lib/format";
import { cn } from "@/lib/utils";

const VERDICT_CLS: Record<Verdict, string> = {
  normal: "bg-status-normal/15 text-status-normal border-status-normal/30",
  jammed: "bg-status-jammed/15 text-status-jammed border-status-jammed/30",
  dark: "bg-status-dark/15 text-status-dark border-status-dark/30",
  suspicious: "bg-status-suspicious/15 text-status-suspicious border-status-suspicious/30",
};

export function VerdictBadge({ verdict, className }: { verdict?: Verdict | null; className?: string }) {
  if (!verdict) return <Badge variant="outline">—</Badge>;
  return (
    <Badge variant="outline" className={cn(VERDICT_CLS[verdict], className)}>
      {VERDICT_LABEL[verdict]}
    </Badge>
  );
}

const CLASS_CLS: Record<EventClass, string> = {
  pending: "text-muted-foreground",
  inconclusive: "text-muted-foreground",
  jammed: VERDICT_CLS.jammed,
  suspicious: VERDICT_CLS.suspicious,
};

export function ClassBadge({ value }: { value: EventClass }) {
  return (
    <Badge variant="outline" className={CLASS_CLS[value]}>
      {CLASS_LABEL[value]}
    </Badge>
  );
}

const RISK_CLS: Record<RiskLevel, string> = {
  low: VERDICT_CLS.normal,
  medium: VERDICT_CLS.jammed,
  high: "bg-orange-500/15 text-orange-500 border-orange-500/30",
  critical: VERDICT_CLS.suspicious,
};

export function RiskBadge({ level, score }: { level?: RiskLevel | null; score?: number | null }) {
  if (!level) return <Badge variant="outline">—</Badge>;
  return (
    <Badge variant="outline" className={RISK_CLS[level]}>
      {RISK_LABEL[level]}
      {score !== null && score !== undefined ? ` · ${score}` : ""}
    </Badge>
  );
}

const DOT_CLS: Record<Verdict, string> = {
  normal: "bg-status-normal",
  jammed: "bg-status-jammed",
  dark: "bg-status-dark",
  suspicious: "bg-status-suspicious",
};

export function StatusDot({ verdict }: { verdict: Verdict }) {
  return <span className={cn("inline-block size-2.5 shrink-0 rounded-full", DOT_CLS[verdict])} />;
}
