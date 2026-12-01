// Stackyard Pro licence, as the core reports it (stackyard-core licence.rs).
// Kept out of api.ts so the Pro module and the free app share one small file.

import { useEffect, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type LicenceState = "free" | "active" | "expired" | "offline" | "refused" | "invalid";

export type Licence = {
  state: LicenceState;
  plan: string | null;
  key_hint: string | null;
  expires: string | null;
  offline_until: string | null;
  refresh_after: string | null;
  features: string[];
  seats: number | null;
  reason: string | null;
  checked_at: string | null;
  buy_url: string;
  /** False when built from the public source: there is no Pro to unlock. */
  included: boolean;
};

const FREE: Licence = {
  state: "free",
  plan: null,
  key_hint: null,
  expires: null,
  offline_until: null,
  refresh_after: null,
  features: [],
  seats: null,
  reason: null,
  checked_at: null,
  buy_url: "https://ljamov.github.io/Stackyard/#pro",
  included: false,
};

// Outside the app (browser previews, screenshots) a stand-in licence that
// `?pro=1` in the address turns on.
const previewPro = !isTauri() && typeof location !== "undefined" && new URLSearchParams(location.search).has("pro");
let preview: Licence = previewPro
  ? { ...FREE, included: true, state: "active", plan: "pro", key_hint: "H3WC", seats: 2 }
  : { ...FREE, included: true };

let current: Licence | null = null;
const listeners = new Set<(l: Licence) => void>();

function publish(l: Licence) {
  current = l;
  listeners.forEach((fn) => fn(l));
}

async function call(cmd: string, args?: Record<string, unknown>): Promise<Licence> {
  if (!isTauri()) {
    if (cmd === "licence_activate") preview = { ...preview, state: "active", plan: "pro", key_hint: String(args?.key ?? "").slice(-4) };
    if (cmd === "licence_deactivate") preview = { ...preview, state: "free", plan: null, key_hint: null };
    return preview;
  }
  return invoke<Licence>(cmd, args);
}

let watching = false;
function watch() {
  if (watching) return;
  watching = true;
  call("licence_status")
    .then(publish)
    .catch(() => publish(FREE));
  if (isTauri()) {
    // The core sends only the status; whether Pro is included never changes.
    void listen<Omit<Licence, "included">>("licence-changed", (e) =>
      publish({ ...e.payload, included: current?.included ?? false }),
    );
  }
}

export const licenceApi = {
  status: () => call("licence_status").then((l) => (publish(l), l)),
  activate: (key: string) => call("licence_activate", { key }).then((l) => (publish(l), l)),
  refresh: () => call("licence_refresh").then((l) => (publish(l), l)),
  deactivate: () => call("licence_deactivate").then((l) => (publish(l), l)),
};

/** The licence, kept up to date. Null until the first answer. */
export function useLicence(): Licence | null {
  const [l, setL] = useState<Licence | null>(current);
  useEffect(() => {
    listeners.add(setL);
    watch();
    if (current) setL(current);
    return () => {
      listeners.delete(setL);
    };
  }, []);
  return l;
}

/** Whether Pro is unlocked (for `feature`, when the licence lists features). */
export function proActive(l: Licence | null, feature?: string): boolean {
  if (!l || !l.included || l.state !== "active") return false;
  return !feature || l.features.length === 0 || l.features.includes(feature) || l.features.includes("all");
}

export function useProActive(feature?: string): boolean {
  return proActive(useLicence(), feature);
}
