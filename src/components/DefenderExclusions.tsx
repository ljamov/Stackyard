import { useEffect, useState } from "react";
import { api, errorText, type DefenderStatus } from "../lib/api";
import { useT } from "../lib/i18n";

/**
 * Windows Defender scans every file PHP opens, which makes the first load of
 * a big site take minutes on a slow disk. This card shows whether the sites'
 * folders, Stackyard's data and its servers are left out of the scans, and
 * gives the command that adds what is missing. Stackyard doesn't run it
 * itself: a program changing Defender's settings is what malware does, and
 * Defender blocks it and trusts the program less afterwards.
 */
export function DefenderExclusions() {
  const t = useT();
  const [status, setStatus] = useState<DefenderStatus | null>(null);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .defenderStatus()
      .then(setStatus)
      .catch(() => setStatus(null));
  }, []);

  if (!status?.supported) return null;
  const missing = [...status.missing.paths, ...status.missing.processes];
  const done = missing.length === 0;

  async function copy() {
    if (!status) return;
    try {
      await navigator.clipboard.writeText(status.command);
      setCopied(true);
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function markAdded() {
    setError(null);
    try {
      setStatus(await api.markDefenderExclusionsAdded());
    } catch (e) {
      setError(errorText(e));
    }
  }

  return (
    <section aria-labelledby="defender-h" className="card stack">
      <h2 id="defender-h">{t("Windows Defender exclusions")}</h2>
      <p className="muted">
        {t("Defender scans every file PHP and the databases open, so the first load of a big site can take minutes. Leaving these folders and programs out of the scans makes sites load much faster.")}
      </p>
      <div className="row wrap centered">
        <span className={`dot ${done ? "ok" : "warn"}`} aria-hidden="true" />
        <span className="small">
          {done
            ? status.read_from_defender
              ? t("All set: Defender leaves these alone.")
              : t("Marked as added. (Windows only shows the list to administrators.)")
            : t("{count} not excluded yet", { count: missing.length })}
        </span>
      </div>
      <ul className="small mono">
        {[...status.wanted.paths, ...status.wanted.processes].map((item) => (
          <li key={item}>
            {item}
            {missing.includes(item) && <span className="muted"> · {t("not excluded")}</span>}
          </li>
        ))}
      </ul>
      {!done && (
        <>
          <p className="small muted">
            {t("Stackyard doesn't change Defender's settings itself, because Windows treats programs that do as malware. To add them: right-click the Start button, choose Terminal (Admin), paste this command and press Enter.")}
          </p>
          <pre className="small mono">{status.command}</pre>
          <div className="row wrap">
            <button type="button" className="btn primary" onClick={copy}>
              {copied ? t("Copied") : t("Copy command")}
            </button>
            <button type="button" className="btn ghost" onClick={markAdded}>
              {t("I've added them")}
            </button>
          </div>
        </>
      )}
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
