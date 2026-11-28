import { LogOut, Monitor, Moon, Radar, Sun } from "lucide-react";

import { MapView } from "@/components/map-view";
import { CasesPage } from "@/components/cases-page";
import { ReportsPage } from "@/components/reports-page";
import { SettingsPage } from "@/components/settings-page";
import { StatusPage } from "@/components/status-page";
import { VesselPanel } from "@/components/vessel-panel";
import { VesselSearch } from "@/components/vessel-search";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useApp, useSession, type Tab } from "@/hooks/use-app";
import type { Theme } from "@/hooks/use-theme";
import { cn } from "@/lib/utils";

export function AppShell({ theme, setTheme, isDark }: { theme: Theme; setTheme: (t: Theme) => void; isDark: boolean }) {
  const { me } = useSession();
  const { tab, setTab, selectedMmsi, logout, wsState } = useApp();
  const isPublic = me.org_kind === "public" || me.role === "superadmin";
  // Settings holds only the tripwire switch for now, which is public-sector and admin-only.
  const showSettings = isPublic && (me.role === "admin" || me.role === "superadmin");

  return (
    <div className="flex h-full flex-col">
      <header className="flex h-12 shrink-0 items-center gap-4 border-b px-4">
        <div className="flex items-center gap-2 font-semibold">
          <Radar className="size-5" /> Carpathum Grid
        </div>
        <Tabs value={tab} onValueChange={(v) => setTab(v as Tab)}>
          <TabsList className="h-8">
            <TabsTrigger value="map">Map</TabsTrigger>
            <TabsTrigger value="reports">Reports</TabsTrigger>
            {isPublic && <TabsTrigger value="cases">Cases</TabsTrigger>}
            <TabsTrigger value="status">Status</TabsTrigger>
            {showSettings && <TabsTrigger value="settings">Settings</TabsTrigger>}
          </TabsList>
        </Tabs>
        <div className="ml-auto flex items-center gap-3">
          <VesselSearch />
          <Tooltip>
            <TooltipTrigger asChild>
              <span
                className={cn(
                  "size-2.5 rounded-full",
                  wsState === "open" ? "bg-emerald-500" : wsState === "connecting" ? "animate-pulse bg-amber-500" : "bg-red-500",
                )}
              />
            </TooltipTrigger>
            <TooltipContent>{wsState === "open" ? "Live updates connected" : wsState === "connecting" ? "Connecting…" : "Live updates offline, retrying"}</TooltipContent>
          </Tooltip>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="sm" className="max-w-56">
                <span className="truncate">{me.email ?? "API key"}</span>
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-60">
              <DropdownMenuLabel className="font-normal">
                <div className="truncate font-medium">{me.org_name ?? "Organisation"}</div>
                <div className="text-xs text-muted-foreground">
                  {me.role} · {me.org_kind}
                </div>
              </DropdownMenuLabel>
              <DropdownMenuSeparator />
              <DropdownMenuRadioGroup value={theme} onValueChange={(v) => setTheme(v as Theme)}>
                <DropdownMenuRadioItem value="light">
                  <Sun className="size-4" /> Light
                </DropdownMenuRadioItem>
                <DropdownMenuRadioItem value="dark">
                  <Moon className="size-4" /> Dark
                </DropdownMenuRadioItem>
                <DropdownMenuRadioItem value="system">
                  <Monitor className="size-4" /> System
                </DropdownMenuRadioItem>
              </DropdownMenuRadioGroup>
              <DropdownMenuSeparator />
              <DropdownMenuItem onClick={() => void logout()}>
                <LogOut className="size-4" /> Sign out
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </header>

      <main className="flex min-h-0 flex-1">
        {/* The map stays mounted so switching tabs doesn't reload it. */}
        <div className={cn("relative min-w-0 flex-1", tab !== "map" && "hidden")}>
          <MapView isDark={isDark} />
        </div>
        {tab === "map" && selectedMmsi !== null && <VesselPanel key={selectedMmsi} mmsi={selectedMmsi} />}
        {tab === "reports" && (
          <div className="min-w-0 flex-1">
            <ReportsPage />
          </div>
        )}
        {tab === "cases" && isPublic && (
          <div className="min-w-0 flex-1">
            <CasesPage />
          </div>
        )}
        {tab === "settings" && showSettings && (
          <div className="min-w-0 flex-1">
            <SettingsPage />
          </div>
        )}
        {tab === "status" && (
          <div className="min-w-0 flex-1">
            <StatusPage />
          </div>
        )}
      </main>
    </div>
  );
}
