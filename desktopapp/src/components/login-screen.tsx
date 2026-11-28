import { Radar } from "lucide-react";
import { useState, type FormEvent } from "react";

import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { useApp } from "@/hooks/use-app";
import { DEFAULT_SERVER } from "@/lib/api";
import { lastLogin } from "@/lib/session";

export function LoginScreen({ notice }: { notice?: string }) {
  const { login } = useApp();
  const last = lastLogin();
  const [server, setServer] = useState(last.serverUrl ?? DEFAULT_SERVER);
  const [email, setEmail] = useState(last.email ?? "");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(notice ?? null);

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await login(server.trim(), email.trim(), password);
    } catch (err) {
      setError(err instanceof Error && err.message !== "authentication required" ? err.message : "Wrong email or password.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex h-full items-center justify-center bg-gradient-to-b from-background to-muted/40 p-6">
      <Card className="w-full max-w-sm">
        <CardHeader className="space-y-3">
          <div className="flex items-center gap-2">
            <div className="flex size-9 items-center justify-center rounded-md bg-primary text-primary-foreground">
              <Radar className="size-5" />
            </div>
            <div>
              <CardTitle>Carpathum Grid</CardTitle>
              <CardDescription>Black Sea vessel screening</CardDescription>
            </div>
          </div>
        </CardHeader>
        <CardContent>
          <form onSubmit={submit} className="space-y-4">
            <div className="space-y-2">
              <Label htmlFor="email">Email</Label>
              <Input id="email" type="email" autoComplete="username" value={email} onChange={(e) => setEmail(e.target.value)} required autoFocus />
            </div>
            <div className="space-y-2">
              <Label htmlFor="password">Password</Label>
              <Input id="password" type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} required />
            </div>
            <details className="text-sm">
              <summary className="cursor-pointer text-muted-foreground">Server</summary>
              <div className="mt-2 space-y-2">
                <Label htmlFor="server">Server address</Label>
                <Input id="server" value={server} onChange={(e) => setServer(e.target.value)} required />
              </div>
            </details>
            {error && (
              <Alert variant="destructive">
                <AlertDescription>{error}</AlertDescription>
              </Alert>
            )}
            <Button type="submit" className="w-full" disabled={busy}>
              {busy ? "Signing in…" : "Sign in"}
            </Button>
          </form>
        </CardContent>
      </Card>
    </div>
  );
}
