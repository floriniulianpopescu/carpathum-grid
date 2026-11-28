import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";

import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Checkbox } from "@/components/ui/checkbox";
import { Label } from "@/components/ui/label";
import { ScrollArea } from "@/components/ui/scroll-area";
import { useSession } from "@/hooks/use-app";

/** Server-wide switches. Shown to public-sector admins only. */
export function SettingsPage() {
  return (
    <ScrollArea className="h-full">
      <div className="mx-auto max-w-3xl space-y-6 p-6">
        <div>
          <h2 className="font-semibold">Settings</h2>
          <p className="text-sm text-muted-foreground">These apply to the whole server, for every user.</p>
        </div>
        <TripwireSimulation />
      </div>
    </ScrollArea>
  );
}

/** The sound tripwire is simulated (no real units in the field), so it is off unless switched on here. */
function TripwireSimulation() {
  const { api, me } = useSession();
  const qc = useQueryClient();
  const sim = useQuery({ queryKey: ["tripwire-simulation"], queryFn: api.tripwireSimulation, refetchInterval: 60_000 });
  const canToggle = !me.via_api_key;
  const toggle = useMutation({
    mutationFn: (enabled: boolean) => api.setTripwireSimulation(enabled),
    onSuccess: (s) => {
      qc.setQueryData(["tripwire-simulation"], s);
      void qc.invalidateQueries({ queryKey: ["tripwires"] });
      void qc.invalidateQueries({ queryKey: ["status"] });
      toast.success(s.enabled ? "Mock tripwire data on: first alert in about 30 s" : "Mock tripwire data off");
    },
    onError: (e) => toast.error(String(e)),
  });
  const s = sim.data;

  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">Kinéis sound tripwires</CardTitle>
        <CardDescription>
          We don't use real Kinéis tripwires, so their engine-noise alerts can only be simulated (mock data). While on, the Sulina
          unit sends a simulated message every {s?.interval_min ?? "…"} min and tripwire cases can form. While off, no tripwire data is
          created.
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
          <Label htmlFor="tripwire-sim">Use mock tripwire data</Label>
        </div>
        {s && !s.available && <p className="text-xs text-muted-foreground">Unavailable: the server reads real Kinéis messages.</p>}
        {s?.available && !canToggle && <p className="text-xs text-muted-foreground">Sign in as a user (not an API key) to change this.</p>}
      </CardContent>
    </Card>
  );
}
