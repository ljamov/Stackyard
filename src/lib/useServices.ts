import { useCallback, useEffect, useState } from "react";
import { api, errorText, type Service, type ServiceProgress } from "./api";
import { useBusy, useActive } from "./tabLife";

/**
 * Services with their live state. Refreshes every few seconds so a crash or
 * restart shows up without a click, and tracks install progress and errors.
 */
export function useServices() {
  const [services, setServices] = useState<Service[]>([]);
  const [progress, setProgress] = useState<Record<string, ServiceProgress>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<Record<string, boolean>>({});
  useBusy(Object.keys(busy).length > 0);

  const reload = useCallback(() => {
    api.listServices().then(setServices).catch(() => {});
  }, []);

  // Behind another tab it rests, and catches up when shown again.
  const shown = useActive();
  useEffect(() => {
    if (!shown) return;
    reload();
    const timer = setInterval(reload, 3000);
    return () => clearInterval(timer);
  }, [reload, shown]);

  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    api
      .onServiceProgress((p) => setProgress((all) => ({ ...all, [p.id]: p })))
      .then((unsubscribe) => (cancelled ? unsubscribe() : (off = unsubscribe)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, []);

  async function run(id: string, action: () => Promise<Service[]>) {
    setErrors(({ [id]: _, ...rest }) => rest);
    setBusy((all) => ({ ...all, [id]: true }));
    try {
      setServices(await action());
    } catch (e) {
      setErrors((all) => ({ ...all, [id]: errorText(e) }));
      reload();
    } finally {
      setBusy(({ [id]: _, ...rest }) => rest);
      setProgress(({ [id]: _, ...rest }) => rest);
    }
  }

  return {
    services,
    progress,
    errors,
    busy,
    install: (id: string) => {
      setServices((all) => all.map((s) => (s.id === id ? { ...s, installing: true } : s)));
      return run(id, () => api.installService(id));
    },
    uninstall: (id: string) => run(id, () => api.uninstallService(id)),
    start: (id: string) => run(id, () => api.startService(id)),
    stop: (id: string) => run(id, () => api.stopService(id)),
    /** Starts every installed, switched-on service at once; returns what could not start. */
    startAll: async (): Promise<string[]> => {
      const waiting = services.filter((s) => s.installed && s.state !== "running" && s.state !== "restarting" && s.state !== "sleeping");
      setBusy((all) => ({ ...all, ...Object.fromEntries(waiting.map((s) => [s.id, true])) }));
      try {
        const done = await api.startAllServices();
        setServices(done.services);
        return done.problems;
      } catch (e) {
        reload();
        return [errorText(e)];
      } finally {
        setBusy((all) => Object.fromEntries(Object.entries(all).filter(([id]) => !waiting.some((s) => s.id === id))));
      }
    },
  };
}

export type ServicesHook = ReturnType<typeof useServices>;
