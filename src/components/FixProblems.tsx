import { useState } from "react";
import { api, errorText, type DoctorCheck } from "../lib/api";
import { useT } from "../lib/i18n";
import { openTab } from "../lib/layout";
import { useBusy } from "../lib/tabLife";

/**
 * Fix problems on Home: checks the web server, services, local names, PHP,
 * databases, disk space and debug logs on demand (nothing runs until the
 * button is pressed), and offers a one-click fix where one is safe.
 */
export function FixProblems() {
  const t = useT();
  const [checks, setChecks] = useState<DoctorCheck[] | null>(null);
  const [running, setRunning] = useState(false);
  const [fixing, setFixing] = useState<string | null>(null);
  const [notes, setNotes] = useState<Record<string, string>>({});
  useBusy(running || fixing !== null);

  async function check() {
    setRunning(true);
    try {
      setChecks(await api.doctorCheck());
    } catch (e) {
      setNotes({ check: errorText(e) });
    } finally {
      setRunning(false);
    }
  }

  async function fix(id: string) {
    setFixing(id);
    try {
      if (id === "system-setup") {
        await api.runSystemSetup();
        setNotes((n) => ({ ...n, [id]: t("Done") }));
      } else if (id === "cleanup") {
        openTab("Settings");
      } else {
        const done = await api.doctorFix(id);
        setNotes((n) => ({ ...n, [id]: done }));
      }
      setChecks(await api.doctorCheck());
    } catch (e) {
      setNotes((n) => ({ ...n, [id]: errorText(e) }));
    } finally {
      setFixing(null);
    }
  }

  const problems = checks?.filter((c) => c.level !== "ok") ?? [];
  const order = { fail: 0, warn: 1, ok: 2 } as const;
  const sorted = [...(checks ?? [])].sort((a, b) => order[a.level] - order[b.level]);

  return (
    <section aria-labelledby="fix-h" className="stack">
      <div className="row between centered">
        <h2 id="fix-h">
          {t("Fix problems")}
          {checks && (
            <span className="muted">
              {" · "}
              {problems.length === 0 ? t("All good") : t("{count} to look at", { count: problems.length })}
            </span>
          )}
        </h2>
        <button type="button" className="btn small" disabled={running} onClick={check}>
          {running ? t("Checking…") : checks ? t("Check again") : t("Check now")}
        </button>
      </div>
      {!checks && !notes.check && (
        <p className="muted small">
          {t("Checks the web server, services, local names and HTTPS, PHP versions, databases, free disk space and WordPress debug logs.")}
        </p>
      )}
      {notes.check && <p className="error small">{notes.check}</p>}
      {checks && (
        <ul className="doctor">
          {sorted.map((c, i) => (
            <li key={`${c.area}-${i}`} className="row centered wrap">
              <span className={`dot ${c.level === "ok" ? "ok" : c.level === "warn" ? "warn" : "error"}`} aria-hidden="true" />
              <div className="grow">
                <div>{c.title}</div>
                {c.detail && <div className="muted small">{c.detail}</div>}
                {c.fix && notes[c.fix.id] && <div className="small">{notes[c.fix.id]}</div>}
              </div>
              {c.fix && (
                <button type="button" className="btn small" disabled={fixing !== null} onClick={() => fix(c.fix!.id)}>
                  {fixing === c.fix.id ? t("Fixing…") : t(c.fix.label)}
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
