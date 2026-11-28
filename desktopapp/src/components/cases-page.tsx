import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { BatteryMedium, Radio } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { RiskBadge } from "@/components/badges";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Checkbox } from "@/components/ui/checkbox";
import { Label } from "@/components/ui/label";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { Textarea } from "@/components/ui/textarea";
import { useSession } from "@/hooks/use-app";
import type { Case, Outcome } from "@/lib/api";
import { fmtTime, timeAgo } from "@/lib/format";

export function CasesPage() {
  const { api } = useSession();
  const cases = useQuery({ queryKey: ["cases"], queryFn: api.cases, refetchInterval: 60_000 });
  const tripwires = useQuery({ queryKey: ["tripwires"], queryFn: api.tripwires, refetchInterval: 60_000 });
  const alerts = useQuery({ queryKey: ["alerts"], queryFn: api.alerts, refetchInterval: 60_000 });

  const open = cases.data?.filter((c) => c.status !== "closed") ?? [];
  const closed = cases.data?.filter((c) => c.status === "closed") ?? [];

  return (
    <ScrollArea className="h-full">
      <div className="mx-auto grid max-w-7xl gap-6 p-6 xl:grid-cols-[1fr_420px]">
        <section className="space-y-4">
          <div>
            <h2 className="font-semibold">Cases</h2>
            <p className="text-sm text-muted-foreground">
              Night engine noise at a Danube tripwire linked with dark Sentinel-1 targets close in time and place.
            </p>
          </div>
          {cases.isLoading && <Skeleton className="h-40" />}
          {cases.data?.length === 0 && <p className="text-sm text-muted-foreground">No cases yet.</p>}
          {open.map((c) => (
            <CaseCard key={c.id} c={c} />
          ))}
          {closed.length > 0 && (
            <details>
              <summary className="cursor-pointer text-sm text-muted-foreground">{closed.length} closed case(s)</summary>
              <div className="mt-3 space-y-3">
                {closed.map((c) => (
                  <CaseCard key={c.id} c={c} />
                ))}
              </div>
            </details>
          )}
        </section>

        <section className="space-y-6">
          <SimulationCard />

          <Card>
            <CardHeader>
              <CardTitle className="text-base">Tripwires</CardTitle>
              <CardDescription>Kinéis satellite IoT units on the riverbanks</CardDescription>
            </CardHeader>
            <CardContent className="space-y-3">
              {tripwires.data?.length === 0 && <p className="text-sm text-muted-foreground">None registered.</p>}
              {tripwires.data?.map((t) => (
                <div key={t.id} className="flex items-center gap-3 text-sm">
                  <Radio className={t.active ? "size-4 text-status-normal" : "size-4 text-muted-foreground"} />
                  <div className="min-w-0 flex-1">
                    <div className="truncate font-medium">{t.name}</div>
                    <div className="text-xs text-muted-foreground">
                      Node {t.node_id} · {t.lat.toFixed(3)}, {t.lon.toFixed(3)} · last message {timeAgo(t.last_alert_at)}
                    </div>
                  </div>
                  {t.battery_pct != null && (
                    <span className="flex items-center gap-1 text-xs text-muted-foreground">
                      <BatteryMedium className="size-4" /> {t.battery_pct}%
                    </span>
                  )}
                </div>
              ))}
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle className="text-base">Recent tripwire messages</CardTitle>
            </CardHeader>
            <CardContent className="px-0">
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead className="pl-6">Node</TableHead>
                    <TableHead>Event</TableHead>
                    <TableHead>Sound</TableHead>
                    <TableHead className="pr-6 text-right">When</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {alerts.data?.slice(0, 25).map((a) => (
                    <TableRow key={a.id}>
                      <TableCell className="pl-6">{a.node_id}</TableCell>
                      <TableCell>
                        <Badge variant={a.event_type === "engine" ? "default" : "outline"}>{a.event_type}</Badge>
                        {a.case_id && <span className="ml-1 text-xs text-muted-foreground">· in case</span>}
                      </TableCell>
                      <TableCell className="tabular-nums">{a.event_type === "heartbeat" ? "—" : `${a.peak_sound} · ${a.duration_s}s`}</TableCell>
                      <TableCell className="pr-6 text-right text-muted-foreground">{timeAgo(a.event_ts)}</TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </CardContent>
          </Card>
        </section>
      </div>
    </ScrollArea>
  );
}

/** The sound tripwire is simulated (no real units in the field), so it is off unless switched on here. */
function SimulationCard() {
  const { api, me } = useSession();
  const qc = useQueryClient();
  const sim = useQuery({ queryKey: ["tripwire-simulation"], queryFn: api.tripwireSimulation, refetchInterval: 60_000 });
  const canToggle = (me.role === "admin" || me.role === "superadmin") && !me.via_api_key;
  const toggle = useMutation({
    mutationFn: (enabled: boolean) => api.setTripwireSimulation(enabled),
    onSuccess: (s) => {
      qc.setQueryData(["tripwire-simulation"], s);
      void qc.invalidateQueries({ queryKey: ["tripwires"] });
      void qc.invalidateQueries({ queryKey: ["status"] });
      toast.success(s.enabled ? "Tripwire simulation on: first alert in about 30 s" : "Tripwire simulation off");
    },
    onError: (e) => toast.error(String(e)),
  });
  const s = sim.data;

  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">Sound tripwire simulation</CardTitle>
        <CardDescription>
          No Kinéis tripwires are planted yet, so their engine-noise alerts can only be simulated. While on, the Sulina unit sends a
          simulated message every {s?.interval_min ?? "…"} min.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-2">
        <div className="flex items-center gap-3">
          <Checkbox
            id="tripwire-sim"
            checked={s?.enabled ?? false}
            disabled={!s?.available || !canToggle || toggle.isPending}
            onCheckedChange={(v) => toggle.mutate(v === true)}
          />
          <Label htmlFor="tripwire-sim">Enable simulated sound tripwire</Label>
        </div>
        {s && !s.available && <p className="text-xs text-muted-foreground">Unavailable: the server reads real Kinéis messages.</p>}
        {s?.available && !canToggle && <p className="text-xs text-muted-foreground">Only an admin can change this.</p>}
      </CardContent>
    </Card>
  );
}

function CaseCard({ c }: { c: Case }) {
  const { api, me } = useSession();
  const qc = useQueryClient();
  const [note, setNote] = useState("");
  const canEdit = me.role !== "viewer" && !me.via_api_key;
  const isAdmin = me.role === "admin" || me.role === "superadmin";
  const users = useQuery({ queryKey: ["users"], queryFn: api.users, enabled: isAdmin && canEdit, staleTime: 300_000 });

  const refresh = () => void qc.invalidateQueries({ queryKey: ["cases"] });
  const assign = useMutation({
    mutationFn: (userId: string) => api.updateCase(c.id, { assigned_to: userId === "none" ? null : userId }),
    onSuccess: () => (toast.success("Case assigned"), refresh()),
    onError: (e) => toast.error(String(e)),
  });
  const outcome = useMutation({
    mutationFn: (o: Outcome) => api.caseOutcome(c.id, o, note),
    onSuccess: () => (toast.success("Inspection result recorded, case closed"), refresh()),
    onError: (e) => toast.error(String(e)),
  });

  return (
    <Card>
      <CardHeader className="pb-3">
        <div className="flex items-center gap-2">
          <RiskBadge level={c.risk_level} />
          <Badge variant="outline">{c.status}</Badge>
          {c.outcome && <Badge variant={c.outcome === "violation" ? "destructive" : "secondary"}>{c.outcome}</Badge>}
          <span className="ml-auto text-xs text-muted-foreground">Updated {timeAgo(c.updated_at)}</span>
        </div>
      </CardHeader>
      <CardContent className="space-y-3 text-sm">
        <p>{c.summary}</p>
        <p className="text-xs text-muted-foreground">
          {c.alert_ids.length} tripwire alert(s) · {c.event_ids.length} dark radar target(s) · opened {fmtTime(c.opened_at)} · {c.lat.toFixed(3)},{" "}
          {c.lon.toFixed(3)}
        </p>
        {canEdit && c.status !== "closed" && (
          <div className="space-y-2 border-t pt-3">
            {isAdmin && (
              <Select value={c.assigned_to ?? "none"} onValueChange={(v) => assign.mutate(v)}>
                <SelectTrigger className="w-64">
                  <SelectValue placeholder="Assign to…" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="none">Unassigned</SelectItem>
                  {users.data?.map((u) => (
                    <SelectItem key={u.id} value={u.id}>
                      {u.name ?? u.email}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
            <Textarea placeholder="Inspection notes" value={note} onChange={(e) => setNote(e.target.value)} rows={2} />
            <div className="flex gap-2">
              <Button size="sm" variant="outline" onClick={() => outcome.mutate("clear")} disabled={outcome.isPending}>
                Clear
              </Button>
              <Button size="sm" variant="destructive" onClick={() => outcome.mutate("violation")} disabled={outcome.isPending}>
                Violation
              </Button>
            </div>
          </div>
        )}
      </CardContent>
    </Card>
  );
}
