import { useEffect, useRef, useState } from "react";
import { api } from "./api";
import { useActive } from "./tabLife";

/** What a service uses now: memory, CPU (share of one core) and time up. */
export type LiveUsage = { memory: number; cpu: number | null; uptime: number };

/**
 * Memory, CPU and time up of the running services, read every few seconds
 * while the screen is shown (nothing is read behind other tabs). The web
 * server's figures include the PHP processes it uses.
 */
export function useServiceUsage(): Record<string, LiveUsage> {
  const shown = useActive();
  const [usage, setUsage] = useState<Record<string, LiveUsage>>({});
  const last = useRef<{ at: number; cpu: Record<string, number> } | null>(null);
  useEffect(() => {
    if (!shown) return;
    let alive = true;
    const read = async () => {
      const list = await api.serviceUsage().catch(() => null);
      if (!alive || !list) return;
      const now = performance.now();
      const merged: Record<string, { memory: number; cpu_ms: number; uptime: number }> = {};
      for (const u of list) {
        const id = u.id.startsWith("php-") ? "caddy" : u.id;
        const m = (merged[id] ??= { memory: 0, cpu_ms: 0, uptime: 0 });
        m.memory += u.memory;
        m.cpu_ms += u.cpu_ms;
        if (!u.id.startsWith("php-")) m.uptime = u.uptime_s;
      }
      const before = last.current;
      const next: Record<string, LiveUsage> = {};
      for (const [id, m] of Object.entries(merged)) {
        const was = before?.cpu[id];
        const cpu = before && was !== undefined && now > before.at ? Math.max(0, ((m.cpu_ms - was) / (now - before.at)) * 100) : null;
        next[id] = { memory: m.memory, cpu, uptime: m.uptime };
      }
      last.current = { at: now, cpu: Object.fromEntries(Object.entries(merged).map(([id, m]) => [id, m.cpu_ms])) };
      setUsage(next);
    };
    void read();
    const timer = window.setInterval(read, 3000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [shown]);
  return usage;
}

export function usageText(u: LiveUsage): string {
  const mb = u.memory / 1024 / 1024;
  const memory = mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${Math.round(mb)} MB`;
  const h = Math.floor(u.uptime / 3600);
  const m = Math.floor((u.uptime % 3600) / 60);
  const up = h > 0 ? `${h} h ${m} min` : `${m} min`;
  return [memory, u.cpu === null ? null : `${u.cpu < 1 ? u.cpu.toFixed(1) : Math.round(u.cpu)}% CPU`, `up ${up}`].filter(Boolean).join(" · ");
}
