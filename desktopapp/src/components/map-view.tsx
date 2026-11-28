import { useQuery } from "@tanstack/react-query";
import * as maplibregl from "maplibre-gl";
import type { GeoJSONSource, MapLayerMouseEvent } from "maplibre-gl";
import type { Feature, FeatureCollection } from "geojson";
import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url";
import { useEffect, useMemo, useRef, useState } from "react";

import { StatusDot } from "@/components/badges";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { useApp, useSession } from "@/hooks/use-app";
import type { LivePosition, Verdict, VesselEvent } from "@/lib/api";
import { CLASS_HEX, KIND_LABEL, VERDICT_HEX, VERDICT_LABEL, daysAgoIso, timeAgo } from "@/lib/format";

// Let Vite bundle MapLibre's worker (its pre-bundled copy is served with a bad MIME type).
maplibregl.setWorkerUrl(workerUrl);

const STYLE = {
  dark: "https://basemaps.cartocdn.com/gl/dark-matter-gl-style/style.json",
  light: "https://basemaps.cartocdn.com/gl/positron-gl-style/style.json",
};
const BLACK_SEA: [number, number] = [34.2, 43.6];
const EMPTY: FeatureCollection = { type: "FeatureCollection", features: [] };

type Layers = { anomalies: boolean; interference: boolean; dark: boolean };

const fc = (features: Feature[]): FeatureCollection => ({ type: "FeatureCollection", features });
const pt = (lon: number, lat: number, props: Record<string, unknown>): Feature => ({
  type: "Feature",
  geometry: { type: "Point", coordinates: [lon, lat] },
  properties: props,
});

export function MapView({ isDark }: { isDark: boolean }) {
  const { api, socket } = useSession();
  const { selectedMmsi, selectVessel, feed } = useApp();
  const container = useRef<HTMLDivElement>(null);
  const mapRef = useRef<maplibregl.Map | null>(null);
  const popup = useRef<maplibregl.Popup | null>(null);
  const positions = useRef(new Map<number, LivePosition>());
  const data = useRef<Record<string, FeatureCollection>>({});
  const [layers, setLayers] = useState<Layers>({ anomalies: true, interference: true, dark: true });
  const [counts, setCounts] = useState<Record<Verdict, number>>({ normal: 0, jammed: 0, dark: 0, suspicious: 0 });
  const [ready, setReady] = useState(0);
  const darkRef = useRef(isDark);
  darkRef.current = isDark;

  // ───── data ─────
  const live = useQuery({ queryKey: ["live"], queryFn: () => api.live(60), refetchInterval: 60_000 });
  const events = useQuery({
    queryKey: ["events", "24h"],
    queryFn: () => api.events({ from: daysAgoIso(1), limit: 2000 }),
    refetchInterval: 120_000,
  });
  const interference = useQuery({ queryKey: ["interference"], queryFn: api.interference, staleTime: 3_600_000 });
  const detections = useQuery({ queryKey: ["detections"], queryFn: () => api.detections({ from: daysAgoIso(7), unmatched: true }) });
  const track = useQuery({
    queryKey: ["track", selectedMmsi],
    queryFn: () => api.track(selectedMmsi!, daysAgoIso(1)),
    enabled: selectedMmsi !== null,
  });

  const setSource = (id: string, value: FeatureCollection) => {
    data.current[id] = value;
    (mapRef.current?.getSource(id) as GeoJSONSource | undefined)?.setData(value);
  };

  // Vessels: REST snapshot + WebSocket deltas, rendered at most once per frame.
  const frame = useRef(0);
  const renderVessels = () => {
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      const c: Record<Verdict, number> = { normal: 0, jammed: 0, dark: 0, suspicious: 0 };
      const feats = [...positions.current.values()].map((p) => {
        c[p.status]++;
        return pt(p.lon, p.lat, { mmsi: p.mmsi, name: p.name ?? "", status: p.status, sog: p.sog ?? null, ts: p.ts });
      });
      setSource("vessels", fc(feats));
      setCounts(c);
    });
  };

  useEffect(() => {
    if (!live.data) return;
    positions.current = new Map(live.data.map((p) => [p.mmsi, p]));
    renderVessels();
  }, [live.data]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    socket.subscribePositions(true);
    return socket.on((ev) => {
      if (ev.type !== "positions") return;
      for (const p of ev.data) positions.current.set(p.mmsi, p);
      renderVessels();
    });
  }, [socket]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const evs = (events.data ?? []).filter((e) => e.kind !== "radar_dark" && e.class !== "pending");
    setSource("events", fc(evs.map((e) => pt(e.lon, e.lat, { id: e.id, mmsi: e.mmsi ?? null, kind: e.kind, cls: e.class, reason: e.reason, at: e.started_at }))));
  }, [events.data, ready]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const cells = interference.data?.cells ?? [];
    setSource(
      "interference",
      fc(
        cells
          .filter((c) => c.boundary.length > 2)
          .map((c) => ({
            type: "Feature",
            geometry: { type: "Polygon", coordinates: [[...c.boundary, c.boundary[0]]] },
            properties: { pct: c.pct_bad, bad: c.bad, good: c.good },
          })),
      ),
    );
  }, [interference.data, ready]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    setSource("dark", fc((detections.data ?? []).map((d) => pt(d.lon, d.lat, { at: d.acquired_at, db: d.peak_db }))));
  }, [detections.data, ready]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const pts = selectedMmsi && track.data ? track.data : [];
    setSource(
      "track",
      pts.length > 1 ? fc([{ type: "Feature", geometry: { type: "LineString", coordinates: pts.map((p) => [p.lon, p.lat]) }, properties: {} }]) : EMPTY,
    );
    mapRef.current?.setFilter("vessel-selected", ["==", ["get", "mmsi"], selectedMmsi ?? -1]);
  }, [track.data, selectedMmsi, ready]); // eslint-disable-line react-hooks/exhaustive-deps

  // Fly to a vessel picked elsewhere (search, feed, reports).
  useEffect(() => {
    const p = selectedMmsi ? positions.current.get(selectedMmsi) : undefined;
    if (p) mapRef.current?.flyTo({ center: [p.lon, p.lat], zoom: Math.max(mapRef.current.getZoom(), 8), speed: 1.6 });
  }, [selectedMmsi]);

  // ───── map setup ─────
  useEffect(() => {
    if (!container.current) return;
    const map = new maplibregl.Map({
      container: container.current,
      style: isDark ? STYLE.dark : STYLE.light,
      center: BLACK_SEA,
      zoom: 5.3,
      attributionControl: { compact: true },
    });
    mapRef.current = map;
    map.addControl(new maplibregl.NavigationControl({ showCompass: false }), "top-right");
    map.addControl(new maplibregl.ScaleControl({ unit: "metric" }), "bottom-right");
    popup.current = new maplibregl.Popup({ closeButton: false, closeOnClick: false, offset: 10, maxWidth: "320px" });

    // (Re)create our layers whenever a basemap style finishes loading.
    map.on("style.load", () => {
      for (const id of ["interference", "dark", "events", "track", "vessels"]) {
        if (!map.getSource(id)) map.addSource(id, { type: "geojson", data: data.current[id] ?? EMPTY });
      }
      map.addLayer({
        id: "interference",
        type: "fill",
        source: "interference",
        paint: {
          "fill-color": ["interpolate", ["linear"], ["get", "pct"], 0.02, "#f2c94c", 0.1, "#f2994a", 0.3, "#eb5757"],
          "fill-opacity": ["interpolate", ["linear"], ["get", "pct"], 0, 0, 0.02, 0.08, 0.1, 0.3, 0.4, 0.5],
        },
      });
      map.addLayer({ id: "track", type: "line", source: "track", paint: { "line-color": "#60a5fa", "line-width": 2, "line-opacity": 0.85 } });
      map.addLayer({
        id: "dark",
        type: "circle",
        source: "dark",
        paint: { "circle-radius": 6, "circle-color": "rgba(0,0,0,0)", "circle-stroke-color": VERDICT_HEX.dark, "circle-stroke-width": 2 },
      });
      map.addLayer({
        id: "events",
        type: "circle",
        source: "events",
        paint: {
          "circle-radius": 4,
          "circle-color": ["match", ["get", "cls"], "jammed", CLASS_HEX.jammed, "suspicious", CLASS_HEX.suspicious, CLASS_HEX.inconclusive],
          "circle-opacity": 0.35,
          "circle-stroke-width": 1,
          "circle-stroke-color": ["match", ["get", "cls"], "jammed", CLASS_HEX.jammed, "suspicious", CLASS_HEX.suspicious, CLASS_HEX.inconclusive],
        },
      });
      map.addLayer({
        id: "vessels",
        type: "circle",
        source: "vessels",
        paint: {
          "circle-radius": ["interpolate", ["linear"], ["zoom"], 4, 2.5, 8, 5, 12, 7],
          "circle-color": ["match", ["get", "status"], "jammed", VERDICT_HEX.jammed, "dark", VERDICT_HEX.dark, "suspicious", VERDICT_HEX.suspicious, VERDICT_HEX.normal],
          "circle-stroke-width": 1,
          "circle-stroke-color": darkRef.current ? "#0b0b0f" : "#ffffff",
        },
      });
      map.addLayer({
        id: "vessel-selected",
        type: "circle",
        source: "vessels",
        filter: ["==", ["get", "mmsi"], -1],
        paint: { "circle-radius": 11, "circle-color": "rgba(0,0,0,0)", "circle-stroke-color": "#60a5fa", "circle-stroke-width": 2.5 },
      });
      setReady((r) => r + 1);
    });

    const pointer = (on: boolean) => () => (map.getCanvas().style.cursor = on ? "pointer" : "");
    for (const id of ["vessels", "events", "dark"]) {
      map.on("mouseenter", id, pointer(true));
      map.on("mouseleave", id, () => {
        pointer(false)();
        popup.current?.remove();
      });
    }
    map.on("mousemove", "vessels", (e: MapLayerMouseEvent) => {
      const p = e.features?.[0]?.properties;
      if (!p) return;
      popup.current
        ?.setLngLat(e.lngLat)
        .setHTML(
          `<div class="text-xs"><div class="font-medium">${esc(p.name || "Unknown")} · ${p.mmsi}</div>` +
            `<div>${VERDICT_LABEL[p.status as Verdict]}${p.sog != null && p.sog !== "null" ? ` · ${Number(p.sog).toFixed(1)} kn` : ""}</div>` +
            `<div class="opacity-70">${timeAgo(p.ts)}</div></div>`,
        )
        .addTo(map);
    });
    map.on("mousemove", "events", (e: MapLayerMouseEvent) => {
      const p = e.features?.[0]?.properties;
      if (!p) return;
      popup.current
        ?.setLngLat(e.lngLat)
        .setHTML(`<div class="text-xs"><div class="font-medium">${KIND_LABEL[p.kind as VesselEvent["kind"]]} · ${p.cls}</div><div>${esc(p.reason)}</div><div class="opacity-70">${timeAgo(p.at)}</div></div>`)
        .addTo(map);
    });
    map.on("mousemove", "dark", (e: MapLayerMouseEvent) => {
      const p = e.features?.[0]?.properties;
      if (!p) return;
      popup.current
        ?.setLngLat(e.lngLat)
        .setHTML(`<div class="text-xs"><div class="font-medium">Dark radar target</div><div>Vessel seen by Sentinel-1 with no AIS nearby</div><div class="opacity-70">${timeAgo(p.at)}</div></div>`)
        .addTo(map);
    });
    map.on("click", "vessels", (e: MapLayerMouseEvent) => {
      const mmsi = Number(e.features?.[0]?.properties?.mmsi);
      if (mmsi) selectVessel(mmsi);
    });
    map.on("click", "events", (e: MapLayerMouseEvent) => {
      const mmsi = Number(e.features?.[0]?.properties?.mmsi);
      if (mmsi) selectVessel(mmsi);
    });

    return () => {
      map.remove();
      mapRef.current = null;
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // Basemap follows the theme.
  const first = useRef(true);
  useEffect(() => {
    if (first.current) return void (first.current = false);
    mapRef.current?.setStyle(isDark ? STYLE.dark : STYLE.light);
  }, [isDark]);

  // Layer toggles.
  useEffect(() => {
    const map = mapRef.current;
    if (!map?.getLayer("events")) return;
    map.setLayoutProperty("events", "visibility", layers.anomalies ? "visible" : "none");
    map.setLayoutProperty("interference", "visibility", layers.interference ? "visible" : "none");
    map.setLayoutProperty("dark", "visibility", layers.dark ? "visible" : "none");
  }, [layers, ready]);

  const total = useMemo(() => Object.values(counts).reduce((a, b) => a + b, 0), [counts]);

  return (
    <div className="relative h-full w-full">
      <div ref={container} className="absolute inset-0 h-full w-full" />

      <div className="absolute top-3 left-3 w-56 space-y-2 rounded-lg border bg-background/90 p-3 text-sm shadow-sm backdrop-blur">
        <div className="text-xs font-medium tracking-wide text-muted-foreground uppercase">Layers</div>
        <Toggle label="Anomalies (24 h)" checked={layers.anomalies} onChange={(v) => setLayers((l) => ({ ...l, anomalies: v }))} />
        <Toggle label="GPS interference" checked={layers.interference} onChange={(v) => setLayers((l) => ({ ...l, interference: v }))} />
        <Toggle label="Dark radar targets (7 d)" checked={layers.dark} onChange={(v) => setLayers((l) => ({ ...l, dark: v }))} />
        {interference.data?.day && <div className="text-xs text-muted-foreground">Interference: {interference.data.day}</div>}
      </div>

      <div className="absolute bottom-8 left-3 rounded-lg border bg-background/90 p-3 text-sm shadow-sm backdrop-blur">
        <div className="mb-1.5 text-xs font-medium tracking-wide text-muted-foreground uppercase">{total.toLocaleString()} vessels live</div>
        {(Object.keys(VERDICT_LABEL) as Verdict[]).map((v) => (
          <div key={v} className="flex items-center gap-2">
            <StatusDot verdict={v} />
            <span className="flex-1">{VERDICT_LABEL[v]}</span>
            <span className="text-muted-foreground tabular-nums">{counts[v]}</span>
          </div>
        ))}
      </div>

      {feed.length > 0 && (
        <div className="absolute right-14 bottom-8 w-80 rounded-lg border bg-background/90 shadow-sm backdrop-blur">
          <div className="border-b px-3 py-2 text-xs font-medium tracking-wide text-muted-foreground uppercase">Live anomalies</div>
          <div className="max-h-64 overflow-y-auto">
            {feed.slice(0, 12).map((e) => (
              <button
                key={e.id}
                className="block w-full border-b px-3 py-2 text-left text-xs last:border-0 hover:bg-accent"
                onClick={() => e.mmsi && selectVessel(e.mmsi)}
              >
                <div className="flex items-center gap-2">
                  <span className="size-2 rounded-full" style={{ background: CLASS_HEX[e.class] }} />
                  <span className="font-medium">{KIND_LABEL[e.kind]}</span>
                  <span className="text-muted-foreground">{e.mmsi ?? "no AIS"}</span>
                  <span className="ml-auto text-muted-foreground">{timeAgo(e.started_at)}</span>
                </div>
                <div className="mt-0.5 line-clamp-2 text-muted-foreground">{e.reason}</div>
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

function Toggle({ label, checked, onChange }: { label: string; checked: boolean; onChange: (v: boolean) => void }) {
  const id = `layer-${label}`;
  return (
    <div className="flex items-center justify-between gap-2">
      <Label htmlFor={id} className="font-normal">
        {label}
      </Label>
      <Switch id={id} checked={checked} onCheckedChange={onChange} />
    </div>
  );
}

function esc(s: unknown) {
  return String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}
