import { useCallback, useEffect, useState } from "react";
import { api, errorText, type Dump } from "../lib/api";
import { useT } from "../lib/i18n";
import { useActive } from "../lib/tabLife";

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/**
 * dump() and dd() calls from web pages, newest first, live: what was dumped,
 * on which page, from which file and line. Works for any PHP site, not only
 * Laravel; catching can be switched off here.
 */
export function DumpsPanel() {
  const t = useT();
  const [catching, setCatching] = useState<boolean | null>(null);
  const [dumps, setDumps] = useState<Dump[]>([]);
  const [host, setHost] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const reload = useCallback(() => {
    api.dumpsList(null).then(setDumps).catch(() => {});
  }, []);
  useEffect(() => {
    api.dumpsCatching().then(setCatching).catch(() => setCatching(false));
  }, []);
  // Rests while the window is minimized or in the tray.
  const active = useActive();
  useEffect(() => {
    if (!active) return;
    reload();
    const timer = setInterval(reload, 1500);
    return () => clearInterval(timer);
  }, [reload, active]);

  async function toggle(on: boolean) {
    setBusy(true);
    setError(null);
    try {
      setCatching(await api.dumpsSetCatching(on));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const hosts = [...new Set(dumps.map((d) => d.host).filter(Boolean))].sort();
  const shown = host ? dumps.filter((d) => d.host === host) : dumps;

  return (
    <div className="stack dumps">
      <div className="row wrap">
        <label className="switch grow">
          <input type="checkbox" role="switch" checked={!!catching} disabled={catching === null || busy} onChange={(e) => void toggle(e.target.checked)} />
          {t("Catch dump() and dd() from web pages")}
        </label>
        {hosts.length > 1 && (
          <select aria-label={t("Site")} value={host} onChange={(e) => setHost(e.target.value)}>
            <option value="">{t("All sites")}</option>
            {hosts.map((h) => (
              <option key={h} value={h}>
                {h}
              </option>
            ))}
          </select>
        )}
        {dumps.length > 0 && (
          <button
            type="button"
            className="btn small ghost"
            onClick={() =>
              api
                .dumpsClear()
                .then(() => setDumps([]))
                .catch(() => {})
            }
          >
            {t("Clear")}
          </button>
        )}
      </div>
      {error && <p className="error small">{error}</p>}
      {shown.length === 0 ? (
        <p className="muted small">
          {catching
            ? t("Call dump($value) or dd($value) in any PHP site's code and open the page. What it shows lands here, with the page and the line it came from.")
            : t("Switch catching on, then call dump($value) or dd($value) in any PHP site's code. Laravel's own dump() keeps working; Stackyard only adds one where there is none.")}
        </p>
      ) : (
        <ol className="dumps-list">
          {shown.map((d, i) => (
            <li key={`${d.time}-${i}`} className="dump">
              <div className="row wrap small">
                <span className="mono muted">{new Date(d.time).toLocaleTimeString()}</span>
                {d.method && <span className="mono strong">{d.method}</span>}
                <span className="mono dump-page" title={`${d.host}${d.uri}`}>
                  {d.host}
                  {d.uri}
                </span>
                <span className="mono muted grow dump-where" title={`${d.file}:${d.line}`}>
                  {fileName(d.file)}:{d.line}
                </span>
                <button type="button" className="btn small ghost" onClick={() => void navigator.clipboard?.writeText(d.text)}>
                  {t("Copy")}
                </button>
              </div>
              <pre className="mono small dump-text">{d.text}</pre>
            </li>
          ))}
        </ol>
      )}
    </div>
  );
}
