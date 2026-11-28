import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CheckCircle2, Loader2, MapPin, ShieldAlert } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { ClassBadge, RiskBadge, VerdictBadge } from "@/components/badges";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Skeleton } from "@/components/ui/skeleton";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { Textarea } from "@/components/ui/textarea";
import { useApp, useSession } from "@/hooks/use-app";
import type { Outcome, Report } from "@/lib/api";
import { KIND_LABEL, fmtTime, timeAgo } from "@/lib/format";
import { cn } from "@/lib/utils";

export function ReportsPage() {
  const { api } = useSession();
  const { selectedReport, openReport } = useApp();
  const reports = useQuery({
    queryKey: ["reports"],
    queryFn: api.reports,
    // poll while anything is still pending, in case a WebSocket event is missed
    refetchInterval: (q) => (q.state.data?.some((r) => r.status === "pending") ? 5000 : 60_000),
  });
  const selected = selectedReport ?? reports.data?.[0]?.id ?? null;

  return (
    <div className="flex h-full min-h-0">
      <div className="flex w-[460px] shrink-0 flex-col border-r">
        <div className="border-b p-4">
          <h2 className="font-semibold">Screening reports</h2>
          <p className="text-sm text-muted-foreground">Order new ones from a vessel on the map.</p>
        </div>
        <ScrollArea className="min-h-0 flex-1">
          {reports.isLoading && <Skeleton className="m-4 h-40" />}
          {reports.data?.length === 0 && <p className="p-4 text-sm text-muted-foreground">No reports yet.</p>}
          {!!reports.data?.length && (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Vessel</TableHead>
                  <TableHead>Verdict</TableHead>
                  <TableHead>Risk</TableHead>
                  <TableHead className="text-right">Ordered</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {reports.data.map((r) => (
                  <TableRow key={r.id} onClick={() => openReport(r.id)} className={cn("cursor-pointer", r.id === selected && "bg-accent")}>
                    <TableCell className="font-medium tabular-nums">{r.mmsi}</TableCell>
                    <TableCell>
                      {r.status === "pending" ? (
                        <span className="flex items-center gap-1 text-sm text-muted-foreground">
                          <Loader2 className="size-3 animate-spin" /> Working
                        </span>
                      ) : r.status === "failed" ? (
                        <Badge variant="destructive">Failed</Badge>
                      ) : (
                        <VerdictBadge verdict={r.verdict} />
                      )}
                    </TableCell>
                    <TableCell>
                      <RiskBadge level={r.risk_level} score={r.risk_score} />
                    </TableCell>
                    <TableCell className="text-right text-muted-foreground">{timeAgo(r.created_at)}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          )}
        </ScrollArea>
      </div>
      <div className="min-w-0 flex-1">{selected ? <ReportView id={selected} /> : null}</div>
    </div>
  );
}

function ReportView({ id }: { id: string }) {
  const { api } = useSession();
  const { selectVessel, setTab } = useApp();
  const report = useQuery({
    queryKey: ["report", id],
    queryFn: () => api.report(id),
    refetchInterval: (q) => (q.state.data?.status === "pending" ? 3000 : false),
  });
  const r = report.data;

  if (report.isLoading || !r) return <Skeleton className="m-6 h-64" />;
  if (r.status === "pending")
    return (
      <div className="flex h-full items-center justify-center gap-2 text-muted-foreground">
        <Loader2 className="size-4 animate-spin" /> Building report for MMSI {r.mmsi}: checking neighbours and Sentinel-1 passes…
      </div>
    );
  if (r.status === "failed")
    return (
      <Alert variant="destructive" className="m-6">
        <AlertTitle>Report failed</AlertTitle>
        <AlertDescription>{r.error}</AlertDescription>
      </Alert>
    );

  const ev = r.evidence;
  return (
    <ScrollArea className="h-full">
      <div className="mx-auto max-w-4xl space-y-6 p-6">
        <div className="flex flex-wrap items-start gap-4">
          <div className="min-w-0 flex-1">
            <h2 className="text-xl font-semibold">{ev?.vessel?.name ?? `MMSI ${r.mmsi}`}</h2>
            <p className="text-sm text-muted-foreground">
              MMSI {r.mmsi}
              {ev?.vessel?.imo ? ` · IMO ${ev.vessel.imo}` : ""} · {fmtTime(r.from)} → {fmtTime(r.to)}
            </p>
          </div>
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              selectVessel(r.mmsi);
              setTab("map");
            }}
          >
            <MapPin className="size-4" /> Show on map
          </Button>
        </div>

        <Card>
          <CardContent className="flex flex-wrap items-center gap-6 pt-6">
            <div>
              <div className="text-xs text-muted-foreground">Verdict</div>
              <VerdictBadge verdict={r.verdict} className="mt-1 px-3 py-1 text-base" />
            </div>
            <div className="min-w-48 flex-1">
              <div className="flex items-center justify-between text-xs text-muted-foreground">
                <span>Risk score</span>
                <RiskBadge level={r.risk_level} score={r.risk_score} />
              </div>
              <div className="mt-2 h-2 overflow-hidden rounded-full bg-muted">
                <div
                  className={cn(
                    "h-full rounded-full",
                    (r.risk_score ?? 0) >= 75 ? "bg-status-suspicious" : (r.risk_score ?? 0) >= 25 ? "bg-status-jammed" : "bg-status-normal",
                  )}
                  style={{ width: `${Math.max(2, r.risk_score ?? 0)}%` }}
                />
              </div>
            </div>
            <div className="text-sm text-muted-foreground">
              {ev?.positions_in_window.toLocaleString()} AIS positions
              <br />
              {ev?.radar_checks.filter((c) => c.acquired_at).length ?? 0} radar passes checked
            </div>
          </CardContent>
        </Card>

        <section>
          <h3 className="mb-2 font-medium">Why</h3>
          <ul className="list-disc space-y-1 pl-5 text-sm">
            {r.explanation.map((x, i) => (
              <li key={i}>{x}</li>
            ))}
          </ul>
        </section>

        <OutcomeBox report={r} />

        {!!ev?.radar_checks.length && (
          <section>
            <h3 className="mb-2 font-medium">Sentinel-1 radar checks</h3>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Pass</TableHead>
                  <TableHead>Status</TableHead>
                  <TableHead>Targets</TableHead>
                  <TableHead>This ship</TableHead>
                  <TableHead>Source</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {ev.radar_checks.map((c) => {
                  const seen = c.detections.some((d) => d.matched_mmsi === r.mmsi);
                  const mismatch = ev.events.some((e) => e.kind === "radar_mismatch" && e.radar_check_id === c.id);
                  return (
                    <TableRow key={c.id}>
                      <TableCell>{fmtTime(c.acquired_at)}</TableCell>
                      <TableCell>{c.status.replace("_", " ")}</TableCell>
                      <TableCell className="tabular-nums">{c.detections.length}</TableCell>
                      <TableCell>
                        {mismatch ? (
                          <span className="text-status-suspicious">Not at reported position</span>
                        ) : seen ? (
                          <span className="text-status-normal">Confirmed</span>
                        ) : (
                          <span className="text-muted-foreground">—</span>
                        )}
                      </TableCell>
                      <TableCell className="text-muted-foreground">{c.source}</TableCell>
                    </TableRow>
                  );
                })}
              </TableBody>
            </Table>
          </section>
        )}

        <section>
          <h3 className="mb-2 font-medium">Anomaly timeline ({ev?.events.length ?? 0})</h3>
          <ol className="space-y-3 border-l pl-4">
            {ev?.events.slice(0, 100).map((e) => (
              <li key={e.id} className="text-sm">
                <div className="flex items-center gap-2">
                  <span className="font-medium">{KIND_LABEL[e.kind]}</span>
                  <ClassBadge value={e.class} />
                  <span className="text-xs text-muted-foreground">{fmtTime(e.started_at)}</span>
                </div>
                <p className="mt-1 text-muted-foreground">{e.reason}</p>
              </li>
            ))}
          </ol>
        </section>

        {ev && (
          <Alert>
            <ShieldAlert className="size-4" />
            <AlertTitle>Data limits</AlertTitle>
            <AlertDescription>
              <ul className="list-disc space-y-1 pl-4">
                {ev.data_limits.map((d, i) => (
                  <li key={i}>{d}</li>
                ))}
              </ul>
            </AlertDescription>
          </Alert>
        )}
      </div>
    </ScrollArea>
  );
}

function OutcomeBox({ report }: { report: Report }) {
  const { api, me } = useSession();
  const qc = useQueryClient();
  const [note, setNote] = useState("");
  const mark = useMutation({
    mutationFn: (o: Outcome) => api.reportOutcome(report.id, o, note),
    onSuccess: () => {
      toast.success("Outcome recorded. It feeds rule tuning.");
      void qc.invalidateQueries({ queryKey: ["report", report.id] });
      void qc.invalidateQueries({ queryKey: ["reports"] });
    },
    onError: (e) => toast.error(String(e)),
  });

  if (report.outcome)
    return (
      <div className="flex items-center gap-2 rounded-lg border p-3 text-sm">
        <CheckCircle2 className="size-4 text-status-normal" />
        Decision recorded: <strong>{report.outcome}</strong>
      </div>
    );
  if (me.role === "viewer" || me.via_api_key) return null;
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-sm">Record the decision</CardTitle>
      </CardHeader>
      <CardContent className="space-y-2">
        <Textarea placeholder="Optional note (what the inspection or check found)" value={note} onChange={(e) => setNote(e.target.value)} rows={2} />
        <div className="flex gap-2">
          <Button variant="outline" onClick={() => mark.mutate("clear")} disabled={mark.isPending}>
            Clear
          </Button>
          <Button variant="destructive" onClick={() => mark.mutate("violation")} disabled={mark.isPending}>
            Violation
          </Button>
        </div>
      </CardContent>
    </Card>
  );
}
