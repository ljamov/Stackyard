// Where a Stackyard Pro part sits in the window. A Pro part only shows with
// the Pro module and an active licence; otherwise the slot shows its
// fallback (usually nothing), so the free app has no Pro tabs, badges or
// locked notes, and an expired licence falls back to the free app.

import type { ReactNode } from "react";
import { PRO_INCLUDED, slots } from "../pro";
import { useLicence, proActive } from "../lib/licence";
import "./pro.css";

/** Whether this build has the Pro part named `name` (locked or not). */
export function hasProSlot(name: string): boolean {
  return PRO_INCLUDED && name in slots;
}

export function ProSlot({
  name,
  feature,
  fallback = null,
  props = {},
}: {
  name: string;
  feature?: string;
  fallback?: ReactNode;
  props?: Record<string, unknown>;
}) {
  const licence = useLicence();
  const Part = PRO_INCLUDED ? slots[name] : undefined;
  if (!Part) return <>{fallback}</>;
  if (!proActive(licence, feature)) return <>{fallback}</>;
  return <Part {...props} />;
}

/** A small "Pro" label for tabs and menu items. */
export function ProBadge() {
  return <span className="badge pro-badge">Pro</span>;
}
