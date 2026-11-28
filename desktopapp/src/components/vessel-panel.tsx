import { useMutation, useQuery } from "@tanstack/react-query";
import { FileSearch, X } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { ClassBadge, VerdictBadge } from "@/components/badges";
import { Button } from "@/components/ui/button";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Separator } from "@/components/ui/separator";
import { Skeleton } from "@/components/ui/skeleton";
import { useApp, useSession } from "@/hooks/use-app";
import { ApiError } from "@/lib/api";
import { KIND_LABEL, daysAgoIso, fmtNum, fmtTime, timeAgo } from "@/lib/format";

export function VesselPanel({ mmsi }: { mmsi: number }) {
  const { api } = useSession();
  const { selectVessel, setTab, openReport } = useApp();
  const [days, setDays] = useState("90");

  const vessel = useQuery({ queryKey: ["vessel", mmsi, "detail"], queryFn: () => api.vessel(mmsi), retry: false });
  const history = useQuery({ queryKey: ["vessel", mmsi, "history"], queryFn: () => api.history(mmsi) });
  const events = useQuery({ queryKey: ["vessel", mmsi, "events"], queryFn: () => api.vesselEvents(mmsi, daysAgoIso(90)) });

  const order = useMutation({
    mutationFn: () => api.createReport(mmsi, daysAgoIso(Number(days))),
    onSuccess: (r) =>
      toast.info("Screening report ordered", {
        description: "You'll be notified when it's ready (radar checks can take a minute).",
        action: { label: "View", onClick: () => (openReport(r.id), setTab("reports")) },
      }),
    onError: (e) => toast.error(e instanceof ApiError && e.status === 403 ? "Your role can't order reports." : String(e)),
  });

  const v = vessel.data;
  const h = history.data;
  const notFound = vessel.error instanceof ApiError && vessel.error.status === 404;

  return (
    <aside className="flex h-full w-[380px] shrink-0 flex-col border-l bg-background">
      <div className="flex items-start gap-2 border-b p-4">
        <div className="min-w-0 flex-1">
          {vessel.isLoading ? (
            <Skeleton className="h-6 w-40" />
          ) : (
            <h2 className="truncate text-lg font-semibold">{v?.name ?? (notFound ? "Unknown vessel" : `MMSI ${mmsi}`)}</h2>
          )}
          <div className="text-sm text-muted-foreground">
            MMSI {mmsi}
            {v?.imo ? ` · IMO ${v.imo}` : ""}
            {v?.callsign ? ` · ${v.callsign}` : ""}
          </div>
        </div>
        {v?.live && <VerdictBadge verdict={v.live.status} />}
        <Button variant="ghost" size="icon" className="-mt-1 -mr-2" onClick={() => selectVessel(null)} aria-label="Close">
          <X className="size-4" />
        </Button>
      </div>

      <ScrollArea className="min-h-0 flex-1">
        <div className="space-y-5 p-4">
          {v && (
            <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-sm">
              <Field label="Last position" value={v.live ? timeAgo(v.live.ts) : timeAgo(v.last_seen)} />
              <Field label="Speed" value={v.live?.sog != null ? `${fmtNum(v.live.sog, 1)} kn` : "—"} />
              <Field label="Destination" value={v.destination ?? "—"} />
              <Field label="Ship type" value={v.ship_type != null ? String(v.ship_type) : "—"} />
              <Field label="First seen" value={fmtTime(v.first_seen)} />
              <Field label="Position" value={v.live ? `${v.live.lat.toFixed(3)}, ${v.live.lon.toFixed(3)}` : "—"} />
            </dl>
          )}

          <div className="space-y-2 rounded-lg border p-3">
            <div className="text-sm font-medium">Screen a voyage</div>
            <p className="text-xs text-muted-foreground">
              Builds a report with a verdict, risk score, Sentinel-1 radar checks and plain-language reasons.
            </p>
            <div className="flex gap-2">
              <Select value={days} onValueChange={setDays}>
                <SelectTrigger className="w-32">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="1">Last 24 h</SelectItem>
                  <SelectItem value="7">Last 7 days</SelectItem>
                  <SelectItem value="30">Last 30 days</SelectItem>
                  <SelectItem value="90">Last 90 days</SelectItem>
                </SelectContent>
              </Select>
              <Button className="flex-1" onClick={() => order.mutate()} disabled={order.isPending}>
                <FileSearch className="size-4" />
                {order.isPending ? "Ordering…" : "Screen voyage"}
              </Button>
            </div>
          </div>

          <section>
            <h3 className="mb-2 text-sm font-medium">History</h3>
            {h ? (
              <div className="grid grid-cols-4 gap-2 text-center">
                <Stat label="Jammed" value={h.jammed} className="text-status-jammed" />
                <Stat label="Suspicious" value={h.suspicious} className="text-status-suspicious" />
                <Stat label="Dark" value={h.dark} className="text-status-dark" />
                <Stat label="Violations" value={h.past_violations} />
              </div>
            ) : (
              <Skeleton className="h-14 w-full" />
            )}
          </section>

          <Separator />

          <section>
            <h3 className="mb-2 text-sm font-medium">Anomalies · last 90 days</h3>
            {events.isLoading && <Skeleton className="h-20 w-full" />}
            {events.data?.length === 0 && <p className="text-sm text-muted-foreground">No anomalies recorded.</p>}
            <ol className="space-y-3">
              {events.data?.slice(0, 60).map((e) => (
                <li key={e.id} className="text-sm">
                  <div className="flex items-center gap-2">
                    <span className="font-medium">{KIND_LABEL[e.kind]}</span>
                    <ClassBadge value={e.class} />
                    <span className="ml-auto text-xs text-muted-foreground">{timeAgo(e.started_at)}</span>
                  </div>
                  <p className="mt-1 text-xs leading-relaxed text-muted-foreground">{e.reason}</p>
                </li>
              ))}
            </ol>
          </section>
        </div>
      </ScrollArea>
    </aside>
  );
}

function Field({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="truncate">{value}</dd>
    </div>
  );
}

function Stat({ label, value, className }: { label: string; value: number; className?: string }) {
  return (
    <div className="rounded-md border p-2">
      <div className={`text-lg font-semibold tabular-nums ${className ?? ""}`}>{value}</div>
      <div className="text-[11px] text-muted-foreground">{label}</div>
    </div>
  );
}
