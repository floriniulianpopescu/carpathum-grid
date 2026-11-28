import { useQuery } from "@tanstack/react-query";

import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Skeleton } from "@/components/ui/skeleton";
import { useApp, useSession } from "@/hooks/use-app";
import { fmtNum, fmtTime, timeAgo } from "@/lib/format";

export function StatusPage() {
  const { api, me } = useSession();
  const { wsState } = useApp();
  const status = useQuery({ queryKey: ["status"], queryFn: api.status, refetchInterval: 10_000 });
  const s = status.data;

  return (
    <ScrollArea className="h-full">
      <div className="mx-auto max-w-5xl space-y-6 p-6">
        <div>
          <h2 className="font-semibold">System status</h2>
          <p className="text-sm text-muted-foreground">
            {api.baseUrl} · server v{s?.version ?? "…"} · started {timeAgo(s?.started_at)}
          </p>
        </div>

        {!s ? (
          <Skeleton className="h-48" />
        ) : (
          <>
            <Card>
              <CardHeader>
                <CardTitle className="text-base">Data sources</CardTitle>
                <CardDescription>"mock" means the server is simulating that source because no credentials are configured. Mock Kinéis tripwire data is switched on or off in Settings (admins).</CardDescription>
              </CardHeader>
              <CardContent className="grid gap-3 sm:grid-cols-2">
                <Source name="AIS positions" value={s.sources.ais} />
                <Source name="Sentinel-1 radar" value={s.sources.radar} />
                <Source name="Kinéis tripwires" value={s.sources.kineis} />
                <Source name="GPSJam interference" value={s.sources.gpsjam} />
              </CardContent>
            </Card>

            <div className="grid grid-cols-2 gap-4 md:grid-cols-4">
              <Metric label="Vessels tracked now" value={fmtNum(s.tracked_vessels)} />
              <Metric label="AIS messages" value={fmtNum(s.messages)} />
              <Metric label="Positions stored" value={fmtNum(s.positions_stored)} />
              <Metric label="Anomalies detected" value={fmtNum(s.events)} />
              <Metric label="Tripwire messages" value={fmtNum(s.tripwire_messages)} />
              <Metric label="Radar requests" value={fmtNum(s.radar_requests)} />
              <Metric label="Database size" value={`${fmtNum(s.db_size_mb)} MB`} />
              <Metric label="Live connection" value={wsState === "open" ? "Connected" : wsState === "connecting" ? "Connecting…" : "Offline"} />
            </div>
            <p className="text-xs text-muted-foreground">Counters reset when the server restarts ({fmtTime(s.started_at)}).</p>
          </>
        )}

        <Card>
          <CardHeader>
            <CardTitle className="text-base">Signed in</CardTitle>
          </CardHeader>
          <CardContent className="grid gap-2 text-sm sm:grid-cols-2">
            <div>
              <span className="text-muted-foreground">User: </span>
              {me.email ?? "API key"}
            </div>
            <div>
              <span className="text-muted-foreground">Role: </span>
              {me.role}
            </div>
            <div>
              <span className="text-muted-foreground">Organisation: </span>
              {me.org_name ?? me.org_id}
            </div>
            <div>
              <span className="text-muted-foreground">Type: </span>
              {me.org_kind === "public" ? "Public sector (tripwires and cases enabled)" : "Commercial"}
            </div>
          </CardContent>
        </Card>
      </div>
    </ScrollArea>
  );
}

function Source({ name, value }: { name: string; value: string }) {
  const mock = value.startsWith("mock");
  const off = value === "none" || value === "disabled";
  return (
    <div className="flex items-center justify-between rounded-md border p-3 text-sm">
      <span>{name}</span>
      <Badge variant={off ? "outline" : mock ? "secondary" : "default"}>{value}</Badge>
    </div>
  );
}

function Metric({ label, value }: { label: string; value: string }) {
  return (
    <Card className="py-4">
      <CardContent className="px-4">
        <div className="text-2xl font-semibold tabular-nums">{value}</div>
        <div className="text-xs text-muted-foreground">{label}</div>
      </CardContent>
    </Card>
  );
}
