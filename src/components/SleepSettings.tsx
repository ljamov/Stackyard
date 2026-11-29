import { useEffect, useState } from "react";
import { api, errorText, type SleepSettings as Sleep } from "../lib/api";
import { useT } from "../lib/i18n";

/**
 * Sleep when idle: MySQL, MariaDB and PHP stop after a while without use and
 * start again on the next visit, which gives their memory back on a computer
 * with little of it. Shown while the module is on.
 */
export function SleepSettings() {
  const t = useT();
  const [sleep, setSleep] = useState<Sleep | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.sleepSettings().then(setSleep).catch(() => setSleep(null));
  }, []);

  if (!sleep?.on) return null;

  function save(next: Sleep) {
    setSleep(next);
    setError(null);
    api
      .setSleepSettings(next.minutes, next.keep_databases, next.keep_php)
      .then(setSleep)
      .catch((e) => setError(errorText(e)));
  }

  return (
    <section aria-labelledby="sleep-h" className="card stack">
      <h2 id="sleep-h">{t("Sleep when idle")}</h2>
      <p className="muted">
        {t("MySQL, MariaDB and PHP stop after this long without use and start again on the next visit, which takes a second or two. Changes apply the next time each one starts.")}
      </p>
      <div className="field narrow">
        <label htmlFor="sleep-minutes">{t("Minutes without use")}</label>
        <input
          id="sleep-minutes"
          type="number"
          min={1}
          max={1440}
          value={sleep.minutes}
          onChange={(e) => {
            const minutes = Math.max(1, Math.min(1440, Number(e.target.value) || 1));
            save({ ...sleep, minutes });
          }}
        />
      </div>
      <label className="row centered">
        <input type="checkbox" checked={sleep.keep_databases} onChange={(e) => save({ ...sleep, keep_databases: e.target.checked })} />
        <span>{t("Keep databases running")}</span>
      </label>
      <label className="row centered">
        <input type="checkbox" checked={sleep.keep_php} onChange={(e) => save({ ...sleep, keep_php: e.target.checked })} />
        <span>{t("Keep PHP running")}</span>
      </label>
      {error && <p className="error small">{error}</p>}
    </section>
  );
}
