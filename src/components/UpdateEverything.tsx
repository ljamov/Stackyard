import { useEffect, useState, type ReactNode } from "react";
import { api, errorText, type PendingUpdate, type UpdateAllProgress } from "../lib/api";
import { useT } from "../lib/i18n";
import { downloadState, Progress } from "./Progress";

const keyOf = (p: PendingUpdate) => `${p.kind}/${p.id}/${p.version}`;

/**
 * "Update everything": finds newer patch releases of every installed runtime
 * and service (PHP 8.4.26 to 8.4.27, never 8.4 to 8.5) and installs them in
 * one go. Running services and PHP stop for their update and start again.
 */
export function UpdateEverything({
  onDone,
  children,
}: {
  onDone?: () => void;
  /** Places the button (for the page header) and the panel (below it). */
  children: (button: ReactNode, panel: ReactNode) => ReactNode;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [checking, setChecking] = useState(false);
  const [pending, setPending] = useState<PendingUpdate[] | null>(null);
  const [checked, setChecked] = useState(0);
  const [failedChecks, setFailedChecks] = useState<string[]>([]);
  const [progress, setProgress] = useState<Record<string, UpdateAllProgress>>({});
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let off: (() => void) | undefined;
    let live = true;
    void api.onUpdateAllProgress((p) => setProgress((all) => ({ ...all, [p.key]: p }))).then((u) => {
      if (live) off = u;
      else u();
    });
    return () => {
      live = false;
      off?.();
    };
  }, []);

  async function check() {
    setOpen(true);
    setChecking(true);
    setError(null);
    setProgress({});
    try {
      const found = await api.updateAllCheck();
      setPending(found.pending);
      setChecked(found.checked);
      setFailedChecks(found.failed);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setChecking(false);
    }
  }

  async function run() {
    if (!pending?.length) return;
    setRunning(true);
    setError(null);
    try {
      await api.updateAllRun(pending);
      onDone?.();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setRunning(false);
    }
  }

  const left = (pending ?? []).filter((p) => progress[keyOf(p)]?.state !== "done");

  const button = (
    <button type="button" className="btn small" disabled={checking || running} onClick={() => void check()}>
      {checking ? t("Checking…") : t("Update everything")}
    </button>
  );
  const panel = open && (
        <section aria-label={t("Update everything")} className="card stack update-all">
          <div className="row">
            <strong className="grow">{t("Update everything")}</strong>
            <button type="button" className="btn small ghost" disabled={running} onClick={() => setOpen(false)}>
              {t("Close")}
            </button>
          </div>
          {checking && <p className="muted">{t("Looking for newer releases of everything installed…")}</p>}
          {!checking && pending && pending.length === 0 && (
            <p className="muted">{t("Everything is up to date ({n} checked).").replace("{n}", String(checked))}</p>
          )}
          {!checking && pending && pending.length > 0 && (
            <>
              <p className="muted small">
                {t(
                  "Newer patch releases of the same versions, so sites keep working as they are. Running services and PHP stop for a moment while theirs is replaced.",
                )}
              </p>
              <ul className="update-all-list">
                {pending.map((p) => {
                  const now = progress[keyOf(p)];
                  return (
                    <li key={keyOf(p)}>
                      <span className="grow">
                        <strong>{p.name}</strong>{" "}
                        <span className="mono muted">
                          {p.installed} → {p.newest}
                        </span>
                      </span>
                      {now?.state === "working" && (
                        <Progress label={p.name} state={downloadState(t, now.step ?? { step: "resolving" })} />
                      )}
                      {now?.state === "done" && <span className="ok">{t("Updated")}</span>}
                      {now?.state === "failed" && (
                        <span className="error small" title={now.error}>
                          {now.error}
                        </span>
                      )}
                    </li>
                  );
                })}
              </ul>
              <div className="row">
                <button type="button" className="btn primary" disabled={running || left.length === 0} onClick={() => void run()}>
                  {running
                    ? t("Updating…")
                    : left.length === 0
                      ? t("All updated")
                      : t("Update {n}").replace("{n}", String(left.length))}
                </button>
              </div>
            </>
          )}
          {failedChecks.length > 0 && (
            <p className="muted small">
              {t("Could not check:")} {failedChecks.join("; ")}
            </p>
          )}
          {error && (
            <p className="error" role="alert">
              {error}
            </p>
          )}
        </section>
  );
  return <>{children(button, panel)}</>;
}
