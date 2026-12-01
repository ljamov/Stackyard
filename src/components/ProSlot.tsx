// Where a Stackyard Pro part sits in the window. Built from the public
// source there is no Pro module, so a slot shows its fallback (usually
// nothing). In the official installer it shows the Pro part once a licence
// is active, and a short note with the way to unlock it before that.

import type { ReactNode } from "react";
import { PRO_INCLUDED, slots } from "../pro";
import { useLicence, proActive } from "../lib/licence";
import { useT } from "../lib/i18n";
import { openTab } from "../lib/layout";
import { api } from "../lib/api";
import "./pro.css";

/** Whether this build has the Pro part named `name` (locked or not). */
export function hasProSlot(name: string): boolean {
  return PRO_INCLUDED && name in slots;
}

export function ProSlot({
  name,
  title,
  feature,
  fallback = null,
  props = {},
}: {
  name: string;
  /** What the part is called, for the locked note. */
  title: string;
  feature?: string;
  fallback?: ReactNode;
  props?: Record<string, unknown>;
}) {
  const licence = useLicence();
  const Part = PRO_INCLUDED ? slots[name] : undefined;
  if (!Part) return <>{fallback}</>;
  if (!licence) return null;
  if (!proActive(licence, feature)) return <ProLocked title={title} />;
  return <Part {...props} />;
}

/** A small "Pro" label for tabs and menu items. */
export function ProBadge() {
  return <span className="badge pro-badge">Pro</span>;
}

export function ProLocked({ title }: { title: string }) {
  const t = useT();
  const licence = useLicence();
  const paused = licence && licence.state !== "free" && licence.state !== "active";
  return (
    <section className="card stack pro-locked">
      <h2>
        {title} <ProBadge />
      </h2>
      <p className="muted">
        {paused
          ? t("Stackyard Pro is paused on this computer. Open Settings › Stackyard Pro to see why and check the licence again.")
          : t("This is part of Stackyard Pro. Everything for local sites stays free; Pro adds the work with live servers, copies of sites and several AI agents at once.")}
      </p>
      <div className="row wrap">
        <button type="button" className="btn primary" onClick={() => openTab("Settings")}>
          {t("Add licence key")}
        </button>
        {licence?.buy_url && (
          <button type="button" className="btn" onClick={() => void api.openLink(licence.buy_url).catch(() => {})}>
            {t("About Stackyard Pro")}
          </button>
        )}
      </div>
    </section>
  );
}
