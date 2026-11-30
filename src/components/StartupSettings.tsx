import { useEffect, useState } from "react";
import { api, errorText, type StartupSettings as Startup } from "../lib/api";
import { useT } from "../lib/i18n";

/** Start with Windows (in the tray, no window) and start the services when Stackyard opens. */
export function StartupSettings() {
  const t = useT();
  const [s, setS] = useState<Startup | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.startupSettings().then(setS).catch(() => setS(null));
  }, []);
  if (!s) return null;
  function save(next: Startup) {
    setS(next);
    api
      .setStartupSettings(next.with_windows, next.start_services)
      .then((v) => {
        setS(v);
        setError(null);
      })
      .catch((e) => setError(errorText(e)));
  }
  return (
    <section aria-labelledby="startup-h" className="card stack">
      <h2 id="startup-h">{t("Startup")}</h2>
      {s.available && (
        <label className="row centered">
          <input type="checkbox" checked={s.with_windows} onChange={(e) => save({ ...s, with_windows: e.target.checked })} />
          <span>{t("Start Stackyard with Windows, in the tray (no window, so it uses little memory)")}</span>
        </label>
      )}
      <label className="row centered">
        <input type="checkbox" checked={s.start_services} onChange={(e) => save({ ...s, start_services: e.target.checked })} />
        <span>{t("Start the services when Stackyard opens")}</span>
      </label>
      {error && <p className="error small">{error}</p>}
    </section>
  );
}
