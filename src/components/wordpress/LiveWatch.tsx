import { useCallback, useEffect, useState } from "react";
import { errorText } from "../../lib/api";
import { useT } from "../../lib/i18n";
import { wp, type WatchView } from "../../lib/wordpress";
import { when } from "./Merge";

/**
 * Live site watch for one copy: whether its live site answered at the last
 * check (every five minutes), how fast, and how long its certificate has
 * left, with a switch and Check now. A notice comes when it goes down.
 */
export function LiveWatch({ domain }: { domain: string }) {
  const t = useT();
  const [view, setView] = useState<WatchView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pick = useCallback((list: WatchView[]) => setView(list.find((v) => v.domain === domain) ?? null), [domain]);

  useEffect(() => {
    const load = () => wp.watchList().then(pick, () => setView(null));
    load();
    const off = wp.onWatch(load);
    return () => void off.then((f) => f());
  }, [pick]);

  async function run(job: () => Promise<WatchView[]>) {
    setBusy(true);
    setError(null);
    try {
      pick(await job());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  if (!view) return null;
  const s = view.state;
  const state = !view.on ? "off" : !s ? "unknown" : s.down ? "down" : s.ok ? "up" : "failing";
  const label =
    state === "off"
      ? t("Not watched")
      : state === "unknown"
        ? t("Not checked yet")
        : state === "down"
          ? t("Down since {date}", { date: when(s!.since) })
          : state === "failing"
            ? t("Did not answer the last check")
            : t("Up · {ms} ms", { ms: s!.ms ?? 0 });
  return (
    <div className="stack tight live-watch" data-state={state}>
      <div className="row wrap between centered">
        <span className="row small">
          <span className="watch-dot" aria-hidden="true" />
          <strong>{label}</strong>
          {view.on && s?.error && <span className="muted">· {s.error}</span>}
          {view.on && s?.cert_days != null && (
            <span className={s.cert_days <= 14 ? "warn" : "muted"}>
              ·{" "}
              {s.cert_days < 0
                ? t("certificate has run out")
                : t("certificate ends in {days} days", { days: s.cert_days })}
            </span>
          )}
          {view.on && s && <span className="muted">· {t("checked {date}", { date: when(s.checked_at) })}</span>}
        </span>
        <span className="row">
          <label className="row small">
            <input type="checkbox" checked={view.on} disabled={busy} onChange={(e) => void run(() => wp.watchSet(domain, e.target.checked))} />
            {t("Watch every 5 minutes")}
          </label>
          {view.on && (
            <button type="button" className="btn small ghost" disabled={busy} onClick={() => void run(() => wp.watchCheck(domain))}>
              {busy ? t("Checking…") : t("Check now")}
            </button>
          )}
        </span>
      </div>
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
