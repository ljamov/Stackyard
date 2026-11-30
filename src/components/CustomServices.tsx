import { useCallback, useEffect, useState } from "react";
import { api, errorText, type CustomService } from "../lib/api";
import { useT } from "../lib/i18n";
import { useBusy } from "../lib/tabLife";

/** Services of your own, from files in services.d. */
export function CustomServices() {
  const t = useT();
  const [list, setList] = useState<CustomService[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [error, setError] = useState<string | null>(null);
  const [log, setLog] = useState<{ id: string; lines: string[] } | null>(null);

  const reload = useCallback(() => {
    api
      .customServices()
      .then(setList)
      .catch((e) => setError(errorText(e)));
  }, []);
  useEffect(reload, [reload]);

  async function act(id: string, action: "start" | "stop" | "restart") {
    setBusy(id);
    setError(null);
    try {
      setList(await api.customServiceAction(id, action));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  async function showLog(id: string) {
    try {
      setLog({ id, lines: await api.customServiceLog(id) });
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (!list) return null;
  return (
    <section className="stack" aria-labelledby="custom-svc-h">
      <div className="row between centered wrap">
        <div>
          <h2 id="custom-svc-h">{t("Your own services")}</h2>
          <p className="muted small">
            {t("Programs of your own, each described in a file in services.d: what to run, its ports, and where to download it from.")}
          </p>
        </div>
        <span className="row">
          <button type="button" className="btn small" onClick={reload}>
            {t("Reload")}
          </button>
          <button
            type="button"
            className="btn small"
            onClick={() => api.openCustomServicesFolder().catch((e) => setError(errorText(e)))}
          >
            {t("Open services.d")}
          </button>
        </span>
      </div>
      {list.length === 0 && (
        <p className="muted small">{t("None yet. Open services.d: it has an example file to copy.")}</p>
      )}
      <div className="grid">
        {list.map((c) => {
          const running = c.state.state === "running";
          return (
            <article key={c.id} className="card stack" aria-label={c.name}>
              <div className="row between centered">
                <span className="strong">{c.name}</span>
                <span className={running ? "small" : "small muted"}>{running ? t("Running") : t("Stopped")}</span>
              </div>
              {c.role && <span className="muted small">{c.role}</span>}
              {c.ports.length > 0 && <span className="mono small">{c.ports.map((p) => `127.0.0.1:${p}`).join(", ")}</span>}
              {c.error ? (
                <p className="error small">
                  {c.id}.toml: {c.error}
                </p>
              ) : (
                <div className="row wrap">
                  <button
                    type="button"
                    className={running ? "btn small" : "btn small primary"}
                    disabled={busy !== null}
                    onClick={() => act(c.id, running ? "stop" : "start")}
                  >
                    {busy === c.id ? t("Working…") : running ? t("Stop") : t("Start")}
                  </button>
                  {running && (
                    <button type="button" className="btn small ghost" disabled={busy !== null} onClick={() => act(c.id, "restart")}>
                      {t("Restart")}
                    </button>
                  )}
                  {running && c.web && (
                    <button type="button" className="btn small ghost" onClick={() => c.web && api.openLink(c.web)}>
                      {t("Open")}
                    </button>
                  )}
                  <button type="button" className="btn small ghost" onClick={() => showLog(c.id)}>
                    {t("Log")}
                  </button>
                </div>
              )}
            </article>
          );
        })}
      </div>
      {log && (
        <section className="card stack" aria-label={t("{name} log", { name: log.id })}>
          <div className="row between centered">
            <span className="strong">{t("{name} log", { name: log.id })}</span>
            <button type="button" className="btn small ghost" onClick={() => setLog(null)}>
              {t("Close")}
            </button>
          </div>
          <pre className="log mono small">{log.lines.length ? log.lines.join("\n") : t("Nothing in the log yet.")}</pre>
        </section>
      )}
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
