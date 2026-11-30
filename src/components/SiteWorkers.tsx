import { useCallback, useEffect, useState } from "react";
import { api, errorText, type ServiceState, type Site, type SiteWorkers, type Worker } from "../lib/api";
import { useT } from "../lib/i18n";
import { Icon } from "./Icon";
import { useActive } from "../lib/tabLife";

function tone(s: ServiceState) {
  return s.state === "running" ? "ok" : s.state === "crashed" ? "error" : s.state === "restarting" ? "warn" : "";
}

/** A site's background workers: queue workers, schedulers and the like,
 * each with Start/Stop, Restart, its log, and "start with the web server". */
export function WorkersTab({ site }: { site: Site }) {
  const t = useT();
  const [data, setData] = useState<SiteWorkers | null>(null);
  const [editing, setEditing] = useState<Worker[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [log, setLog] = useState<{ name: string; lines: string[] } | null>(null);
  const shown = useActive();

  const load = useCallback(() => {
    api
      .siteWorkers(site.domain)
      .then((d) => {
        setData(d);
        setError(null);
      })
      .catch((e) => setError(errorText(e)));
  }, [site.domain]);
  useEffect(load, [load]);
  // States change on their own (a crash, a restart), so look again now and then while shown.
  useEffect(() => {
    if (!shown || !data || data.workers.length === 0 || editing) return;
    const timer = window.setInterval(load, 4000);
    return () => window.clearInterval(timer);
  }, [shown, data, editing, load]);
  useEffect(() => {
    if (!log || !shown) return;
    const read = () => api.workerLog(site.domain, log.name).then((lines) => setLog((l) => (l && l.name === log.name ? { ...l, lines } : l)));
    const timer = window.setInterval(read, 2000);
    return () => window.clearInterval(timer);
  }, [log?.name, site.domain, shown]); // eslint-disable-line react-hooks/exhaustive-deps

  async function act(name: string, action: "start" | "stop" | "restart") {
    setBusy(name);
    try {
      setData(await api.workerAction(site.domain, name, action));
      setError(null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  async function save(list: Worker[]) {
    setBusy("save");
    try {
      setData(await api.saveSiteWorkers(site.domain, list));
      setEditing(null);
      setError(null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  async function showLog(name: string) {
    if (log?.name === name) return setLog(null);
    setLog({ name, lines: await api.workerLog(site.domain, name).catch(() => []) });
  }

  if (!data) return error ? <p role="alert" className="error small">{error}</p> : <p className="muted small">{t("Loading…")}</p>;
  if (data.parked) {
    return <p className="muted small">{t("This site comes from a parked folder, which keeps no settings. Add the folder as its own site to give it workers.")}</p>;
  }
  const plain = (w: Worker): Worker => ({ name: w.name, command: w.command, auto_start: w.auto_start });

  return (
    <div className="stack workers">
      <p className="muted small">
        {t("Commands that keep running beside the site, like a queue worker or a scheduler. Each runs in the project folder with the site's versions and variables, has its own log, and starts again if it crashes.")}
      </p>

      {editing ? (
        <form
          className="stack"
          onSubmit={(e) => {
            e.preventDefault();
            void save(editing);
          }}
        >
          {editing.map((w, i) => (
            <div key={i} className="row wrap worker-edit">
              <input
                aria-label={t("Name")}
                placeholder={t("Name")}
                value={w.name}
                onChange={(e) => setEditing(editing.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)))}
              />
              <input
                className="mono grow"
                aria-label={t("Command")}
                placeholder="php artisan queue:work"
                value={w.command}
                onChange={(e) => setEditing(editing.map((x, j) => (j === i ? { ...x, command: e.target.value } : x)))}
              />
              <label className="row small">
                <input
                  type="checkbox"
                  checked={w.auto_start}
                  onChange={(e) => setEditing(editing.map((x, j) => (j === i ? { ...x, auto_start: e.target.checked } : x)))}
                />
                {t("Start with the web server")}
              </label>
              <button type="button" className="btn ghost small" aria-label={t("Remove {name}", { name: w.name || t("worker") })} onClick={() => setEditing(editing.filter((_, j) => j !== i))}>
                <Icon name="trash" />
              </button>
            </div>
          ))}
          <div className="row wrap">
            <button type="button" className="btn small" onClick={() => setEditing([...editing, { name: "", command: "", auto_start: false }])}>
              <Icon name="plus" /> {t("Add a worker")}
            </button>
            <span className="grow" />
            <button type="button" className="btn ghost small" onClick={() => setEditing(null)}>
              {t("Cancel")}
            </button>
            <button type="submit" className="btn primary small" disabled={busy === "save"}>
              {t("Save")}
            </button>
          </div>
        </form>
      ) : (
        <>
          {data.workers.length === 0 && <p className="small">{t("No workers yet.")}</p>}
          {data.workers.map((w) => {
            const up = w.state.state === "running" || w.state.state === "restarting";
            const label =
              w.state.state === "running"
                ? t("Running")
                : w.state.state === "restarting"
                  ? t("Starting again (try {n})", { n: w.state.attempt })
                  : w.state.state === "crashed"
                    ? t("Stopped with an error")
                    : t("Stopped");
            return (
              <div key={w.id} className="worker">
                <div className="row wrap">
                  <span className="strong">{w.name}</span>
                  <span className={`status small ${tone(w.state)}`}>
                    <span className={`dot ${tone(w.state)}`} aria-hidden="true" />
                    {label}
                  </span>
                  {w.auto_start && <span className="muted small">{t("starts with the web server")}</span>}
                  <span className="grow" />
                  {up ? (
                    <>
                      <button type="button" className="btn ghost small" disabled={busy === w.name} onClick={() => act(w.name, "restart")}>
                        <Icon name="restart" /> {t("Restart")}
                      </button>
                      <button type="button" className="btn small" disabled={busy === w.name} onClick={() => act(w.name, "stop")}>
                        <Icon name="stop" /> {t("Stop")}
                      </button>
                    </>
                  ) : (
                    <button type="button" className="btn primary small" disabled={busy === w.name} onClick={() => act(w.name, "start")}>
                      <Icon name="play" /> {t("Start")}
                    </button>
                  )}
                  <button type="button" className="btn ghost small" aria-expanded={log?.name === w.name} onClick={() => showLog(w.name)}>
                    {t("Log")}
                  </button>
                </div>
                <code className="mono small muted">{w.command}</code>
                {log?.name === w.name && (
                  <pre className="log mono small worker-log">{log.lines.length ? log.lines.join("\n") : t("Nothing in the log yet.")}</pre>
                )}
              </div>
            );
          })}
          <div className="row wrap">
            <button type="button" className="btn small" onClick={() => setEditing(data.workers.length ? data.workers.map(plain) : [{ name: "", command: "", auto_start: false }])}>
              <Icon name="edit" /> {data.workers.length ? t("Change workers") : t("Add a worker")}
            </button>
          </div>
          {data.suggestions.length > 0 && (
            <div className="stack worker-suggestions">
              <span className="small strong">{t("This project may need")}</span>
              {data.suggestions.map((s) => (
                <div key={s.command} className="row wrap">
                  <span className="small">{s.name}</span>
                  <code className="mono small muted grow">{s.command}</code>
                  <button type="button" className="btn ghost small" disabled={busy === "save"} onClick={() => save([...data.workers.map(plain), s])}>
                    <Icon name="plus" /> {t("Add")}
                  </button>
                </div>
              ))}
            </div>
          )}
        </>
      )}
      {error && (
        <p role="alert" className="error small">
          {error}
        </p>
      )}
    </div>
  );
}
