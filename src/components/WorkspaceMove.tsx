import { useEffect, useState } from "react";
import { api, errorText, type WorkspaceContents, type WorkspaceProgress, type WorkspaceSummary } from "../lib/api";
import { useT } from "../lib/i18n";
import { useBusy } from "../lib/tabLife";
import { Progress, packState } from "./Progress";

function size(bytes: number) {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
  return `${Math.max(0.1, bytes / 1024 ** 2).toFixed(1)} MB`;
}

/**
 * Move to a new computer: every site (files, settings, database) and the
 * settings in one file, and bringing such a file in on the other side.
 */
export function WorkspaceMove() {
  const t = useT();
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [progress, setProgress] = useState<WorkspaceProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [file, setFile] = useState<{ path: string; contents: WorkspaceContents } | null>(null);
  const [picked, setPicked] = useState<string[]>([]);
  const [withSettings, setWithSettings] = useState(false);
  const [summary, setSummary] = useState<WorkspaceSummary | null>(null);

  useEffect(() => {
    const off = api.onWorkspaceProgress(setProgress);
    return () => void off.then((f) => f());
  }, []);

  async function run(label: string, work: () => Promise<void>) {
    setBusy(label);
    setError(null);
    setDone(null);
    setProgress(null);
    try {
      await work();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
      setProgress(null);
    }
  }

  const exportAll = () =>
    run(t("Packing every site…"), async () => {
      const dest = await api.pickSaveFile(t("Save the workspace"), await api.workspaceDefaultName());
      if (!dest) return;
      const made = await api.exportWorkspace(dest);
      const left = made.left_out.map(([d, why]) => `${d} (${why})`).join("; ");
      setDone(
        t("Saved {n} sites and the settings to {file}.", { n: made.sites.length, file: dest }) +
          (left ? ` ${t("Left out: {left}", { left })}` : ""),
      );
    });

  const choose = () =>
    run(t("Reading the file…"), async () => {
      const [path] = await api.pickFiles(t("Pick the workspace file"), undefined, false);
      if (!path) return;
      const contents = await api.inspectWorkspace(path);
      setFile({ path, contents });
      setPicked(contents.sites.map((s) => s.domain));
      setWithSettings(false);
      setSummary(null);
    });

  const bringIn = () =>
    file &&
    run(t("Bringing the sites in…"), async () => {
      setSummary(await api.importWorkspace(file.path, { sites: picked, settings: withSettings }));
      setFile(null);
    });

  const step = progress?.stage ? packState(t, progress as never) : null;

  return (
    <section className="card stack" aria-labelledby="ws-h">
      <h2 id="ws-h">{t("Move to another computer")}</h2>
      <p className="muted small">
        {t(
          "One file with every site (files, settings and database) and Stackyard's settings. On the other computer, open it here; sites already there are left alone.",
        )}
      </p>
      <div className="row wrap">
        <button type="button" className="btn" disabled={busy !== null} onClick={exportAll}>
          {t("Save the workspace…")}
        </button>
        <button type="button" className="btn" disabled={busy !== null} onClick={choose}>
          {t("Open a workspace file…")}
        </button>
      </div>
      {file && (
        <div className="stack">
          <p className="small">
            {t("Made {date} by Stackyard {version}.", {
              date: new Date(file.contents.created).toLocaleString(),
              version: file.contents.made_by,
            })}
          </p>
          {file.contents.sites.map((s) => (
            <label key={s.domain} className="row small">
              <input
                type="checkbox"
                checked={picked.includes(s.domain)}
                onChange={(e) =>
                  setPicked((p) => (e.target.checked ? [...p, s.domain] : p.filter((d) => d !== s.domain)))
                }
              />
              <span className="mono">{s.domain}</span>
              <span className="muted">
                {size(s.size)}
                {s.has_database ? ` · ${t("with its database")}` : ""}
              </span>
            </label>
          ))}
          {file.contents.has_settings && (
            <label className="row small">
              <input type="checkbox" checked={withSettings} onChange={(e) => setWithSettings(e.target.checked)} />
              {t("Also replace this computer's settings (yours are kept as settings.before-import.toml)")}
            </label>
          )}
          <div className="row">
            <button
              type="button"
              className="btn primary"
              disabled={busy !== null || (picked.length === 0 && !withSettings)}
              onClick={bringIn}
            >
              {t("Bring in {n} sites", { n: picked.length })}
            </button>
            <button type="button" className="btn ghost" onClick={() => setFile(null)}>
              {t("Cancel")}
            </button>
          </div>
        </div>
      )}
      {busy && (
        <>
          <p className="muted small">
            {progress?.site
              ? t("{busy} {site} ({index} of {total})", {
                  busy,
                  site: progress.site,
                  index: progress.index,
                  total: progress.total,
                })
              : busy}
          </p>
          {step && <Progress label={busy} state={step} />}
        </>
      )}
      {done && (
        <p className="notice small" role="status">
          {done}
        </p>
      )}
      {summary && (
        <div className="notice small stack" role="status">
          <span>
            {summary.added.length
              ? t("Added {list}.", { list: summary.added.join(", ") })
              : t("No sites were added.")}
            {summary.settings_replaced ? ` ${t("Settings replaced.")}` : ""}
          </span>
          {summary.skipped.map(([d, why]) => (
            <span key={d} className="warn">
              {d}: {why}
            </span>
          ))}
          {summary.notes.map((n) => (
            <span key={n}>{n}</span>
          ))}
        </div>
      )}
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
