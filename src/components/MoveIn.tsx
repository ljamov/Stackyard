import { useEffect, useState } from "react";
import { api, errorText, type MoveInFound, type MoveInResult } from "../lib/api";
import { useT } from "../lib/i18n";
import { useBusy } from "../lib/tabLife";

const TOOL_NAME = { xampp: "XAMPP", laragon: "Laragon", local: "Local", studio: "WordPress Studio" } as const;

/** Site names as Stackyard makes them from a folder's name. */
function siteName(folder: string) {
  return folder.toLowerCase().replace(/[^a-z0-9]/g, "-").replace(/^-+|-+$/g, "") || "site";
}

/**
 * Move in from XAMPP, Laragon, Local and WordPress Studio: their sites are
 * added where they are, and their databases copied and checked.
 */
export function MoveIn() {
  const t = useT();
  const [found, setFound] = useState<MoveInFound[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<MoveInResult | null>(null);

  useEffect(() => {
    const off = api.onMoveInProgress((db) => setBusy(db === "starting" ? t("Starting the other tool's MySQL…") : t("Copying {db}…", { db })));
    return () => void off.then((f) => f());
  }, [t]);

  async function look() {
    setBusy(t("Looking…"));
    setError(null);
    setResult(null);
    try {
      const list = await api.moveInFind();
      setFound(list);
      setPicked(new Set(list.flatMap((f) => f.sites.filter((_, i) => !f.taken[i]).map((s) => s.path))));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  async function bring() {
    if (!found) return;
    const sites = found.flatMap((f) => f.sites).filter((s) => picked.has(s.path));
    setBusy(t("Adding the sites…"));
    setError(null);
    try {
      setResult(await api.moveInBring(sites.map((s) => ({ name: s.name, path: s.path, database: s.database, server: s.server }))));
      setFound(null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  const withDatabases = found?.some((f) => f.sites.some((s) => picked.has(s.path) && s.database));

  return (
    <section className="card stack" aria-labelledby="movein-h">
      <h2 id="movein-h">{t("Move in from another tool")}</h2>
      <p className="muted small">
        {t(
          "Finds sites in XAMPP, Laragon, Local and WordPress Studio and adds them to Stackyard where they are. Their MySQL databases are copied into Stackyard's and checked table by table. Nothing in the other tool is changed, and sites or databases Stackyard has already are left alone.",
        )}
      </p>
      {!found && (
        <div className="row">
          <button type="button" className="btn" disabled={busy !== null} onClick={look}>
            {t("Look for other tools")}
          </button>
        </div>
      )}
      {found && found.length === 0 && <p className="muted small">{t("No XAMPP, Laragon, Local or WordPress Studio sites were found.")}</p>}
      {found?.map((f) => (
        <div key={f.root} className="stack">
          <span className="small strong">
            {TOOL_NAME[f.tool]} <span className="muted mono">{f.root}</span>
          </span>
          {f.sites.map((s, i) => (
            <label key={s.path} className="row small wrap">
              <input
                type="checkbox"
                disabled={Boolean(f.taken[i])}
                checked={picked.has(s.path)}
                onChange={(e) =>
                  setPicked((p) => {
                    const next = new Set(p);
                    if (e.target.checked) next.add(s.path);
                    else next.delete(s.path);
                    return next;
                  })
                }
              />
              <span className="mono">{siteName(s.name)}.stack</span>
              <span className="muted">
                {s.database ? t("database {db}", { db: s.database }) : s.sqlite ? t("database in its folder (SQLite)") : t("no database")}
              </span>
              {f.taken[i] && <span className="warn">{f.taken[i]}</span>}
            </label>
          ))}
        </div>
      ))}
      {found && found.length > 0 && (
        <>
          {withDatabases && (
            <p className="warn small">{t("Stop MySQL in the other tool first: Stackyard starts it for a moment on its own port to copy the databases.")}</p>
          )}
          <div className="row">
            <button type="button" className="btn primary" disabled={busy !== null || picked.size === 0} onClick={bring}>
              {t("Move in {n} sites", { n: picked.size })}
            </button>
            <button type="button" className="btn ghost" onClick={() => setFound(null)}>
              {t("Cancel")}
            </button>
          </div>
        </>
      )}
      {busy && <p className="muted small">{busy}</p>}
      {result && (
        <div className="notice small stack" role="status">
          <span>{result.added.length ? t("Added {list}.", { list: result.added.join(", ") }) : t("No sites were added.")}</span>
          {result.databases.map((d) => (
            <span key={d.name}>
              {t("Copied {db}: {tables} tables, {rows} rows, every table checked.", {
                db: d.name,
                tables: d.tables,
                rows: d.rows.toLocaleString(),
              })}
            </span>
          ))}
          {result.problems.map((p) => (
            <span key={p} className="warn">
              {p}
            </span>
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
