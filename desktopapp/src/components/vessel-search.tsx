import { useQuery } from "@tanstack/react-query";
import { Search } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { Input } from "@/components/ui/input";
import { useApp, useSession } from "@/hooks/use-app";
import { timeAgo } from "@/lib/format";

/** Search by name, MMSI or IMO; picking a result opens it on the map. */
export function VesselSearch() {
  const { api } = useSession();
  const { selectVessel, setTab } = useApp();
  const [q, setQ] = useState("");
  const [debounced, setDebounced] = useState("");
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const t = setTimeout(() => setDebounced(q.trim()), 250);
    return () => clearTimeout(t);
  }, [q]);

  useEffect(() => {
    const close = (e: MouseEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", close);
    return () => document.removeEventListener("mousedown", close);
  }, []);

  const results = useQuery({
    queryKey: ["search", debounced],
    queryFn: () => api.searchVessels(debounced),
    enabled: debounced.length >= 2,
  });

  return (
    <div ref={box} className="relative w-72">
      <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
      <Input
        value={q}
        onChange={(e) => (setQ(e.target.value), setOpen(true))}
        onFocus={() => setOpen(true)}
        placeholder="Search vessel, MMSI or IMO"
        className="h-8 pl-8"
      />
      {open && debounced.length >= 2 && (
        <div className="absolute top-full z-50 mt-1 w-full overflow-hidden rounded-md border bg-popover text-sm shadow-md">
          {results.isLoading && <div className="p-3 text-muted-foreground">Searching…</div>}
          {results.data?.length === 0 && <div className="p-3 text-muted-foreground">No vessels found.</div>}
          {results.data?.map((v) => (
            <button
              key={v.mmsi}
              className="block w-full px-3 py-2 text-left hover:bg-accent"
              onClick={() => {
                selectVessel(v.mmsi);
                setTab("map");
                setOpen(false);
                setQ("");
              }}
            >
              <div className="font-medium">{v.name ?? "Unknown"}</div>
              <div className="text-xs text-muted-foreground">
                MMSI {v.mmsi}
                {v.imo ? ` · IMO ${v.imo}` : ""} · seen {timeAgo(v.last_seen)}
              </div>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
