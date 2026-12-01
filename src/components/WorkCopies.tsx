import { useCallback, useEffect, useState } from "react";
import { api, errorText, type CopyChanges, type CopyInfo, type Site } from "../lib/api";
import { useT } from "../lib/i18n";
import { useBusy } from "../lib/tabLife";
import { ExternalLink } from "./ExternalLink";

function size(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 ** 2) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
}

type Changed = (domain?: string) => void;

/**
 * Copies of a site to try changes on (redesign.shop.stack beside shop.stack),
 * and on a copy, its changes to review and merge into the site.
 */
export function WorkCopies({ site, onChanged }: { site: Site; onChanged: Changed }) {
  const t = useT();
  const wordpress = site.framework === "WordPress" || site.framework === "WooCommerce";
  const [copyOf, setCopyOf] = useState<CopyInfo | null | undefined>(undefined);
  const [copies, setCopies] = useState<CopyInfo[]>([]);
  const [name, setName] = useState("redesign");
  const [withDb, setWithDb] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);

  const reload = useCallback(() => {
    api.copyOf(site.domain).then(setCopyOf).catch(() => setCopyOf(null));
    api.copiesList(site.domain).then(setCopies).catch(() => setCopies([]));
  }, [site.domain]);
  useEffect(reload, [reload]);
  useEffect(() => {
    const off = api.onCopyProgress((p) => {
      if (p.parent === site.domain) setBusy(p.message);
    });
    return () => void off.then((f) => f());
  }, [site.domain]);

  if (copyOf === undefined) return null;
  if (copyOf) {
    return (
      <section className="stack" aria-label={t("Copy")}>
        <span className="strong">{t("A copy of {site}", { site: copyOf.parent })}</span>
        <p className="muted small">
          {t("Changes made here stay here until you merge them into {site}. This copy's .env keeps its own address and database and never goes to the site.", { site: copyOf.parent })}
        </p>
        <CopyReview copy={copyOf} onGone={() => onChanged(copyOf.parent)} />
      </section>
    );
  }
  if (wordpress) {
    return (
      <p className="muted small">
        {t("For WordPress, use WordPress › Environments › New staging: it makes checkout.{site} the same way and also changes addresses inside the database and merges settings.", { site: site.domain })}
      </p>
    );
  }
  const valid = /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/.test(name.trim());
  return (
    <section className="stack" aria-label={t("Copies")}>
      <span className="strong">{t("Try changes on a copy")}</span>
      <p className="muted small">
        {t("A copy gets its own address, folder and database, so a redesign or an AI agent can change it freely. When it looks right, merge its changes into this site.")}
      </p>
      <form
        className="row wrap"
        onSubmit={(e) => {
          e.preventDefault();
          setError(null);
          setBusy(t("Making the copy…"));
          api
            .copyCreate({ parent: site.domain, name: name.trim(), database: withDb })
            .then((made) => {
              reload();
              onChanged();
              setOpen(made.domain);
            })
            .catch((e) => setError(errorText(e)))
            .finally(() => setBusy(null));
        }}
      >
        <input
          aria-label={t("Copy name")}
          className="mono"
          value={name}
          onChange={(e) => setName(e.target.value.toLowerCase())}
          disabled={busy !== null}
        />
        <span className="mono muted">.{site.domain}</span>
        <label className="row small">
          <input type="checkbox" checked={withDb} onChange={(e) => setWithDb(e.target.checked)} />
          {t("Copy the database too")}
        </label>
        <button type="submit" className="btn" disabled={busy !== null || !valid}>
          {t("Make copy")}
        </button>
      </form>
      {busy && <p className="muted small" role="status">{busy}</p>}
      {copies.length > 0 && (
        <div className="stack tight">
          {copies.map((c) => (
            <div key={c.domain} className="stack tight">
              <div className="list-row">
                <span className="stack tight">
                  <ExternalLink url={`https://${c.domain}`} />
                  <span className="muted small">
                    {c.database ? t("Own database {name}", { name: c.database.name }) : t("Shares no database")}
                    {c.merged ? ` · ${t("last merged {when}", { when: new Date(c.merged).toLocaleString() })}` : ""}
                  </span>
                </span>
                <button type="button" className="btn small" onClick={() => setOpen(open === c.domain ? null : c.domain)}>
                  {open === c.domain ? t("Close") : t("Review and merge")}
                </button>
              </div>
              {open === c.domain && (
                <CopyReview
                  copy={c}
                  onGone={() => {
                    setOpen(null);
                    reload();
                    onChanged();
                  }}
                />
              )}
            </div>
          ))}
        </div>
      )}
      {error && (
        <p role="alert" className="error small">
          {error}
        </p>
      )}
    </section>
  );
}

/** A copy's changes, with Merge, Undo, the database, and Delete. */
export function CopyReview({ copy, onGone }: { copy: CopyInfo; onGone: () => void }) {
  const t = useT();
  const [changes, setChanges] = useState<CopyChanges | null>(null);
  const [take, setTake] = useState<string[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [done, setDone] = useState<string | null>(null);
  const [undoId, setUndoId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [ask, setAsk] = useState<"merge" | "database" | "delete" | null>(null);

  const load = useCallback(() => {
    setError(null);
    api
      .copyChanges(copy.domain)
      .then((c) => {
        setChanges(c);
        setTake([]);
      })
      .catch((e) => setError(errorText(e)));
  }, [copy.domain]);
  useEffect(load, [load]);

  async function run(label: string, work: () => Promise<string>) {
    setBusy(label);
    setError(null);
    setDone(null);
    setAsk(null);
    try {
      setDone(await work());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  const files = changes?.files ?? [];
  const conflicts = files.filter((f) => f.conflict);
  const going = files.filter((f) => !f.conflict || take.includes(f.path)).length;
  const label = { added: t("Added"), changed: t("Changed"), deleted: t("Deleted") };
  return (
    <div className="stack">
      {!changes ? (
        <p className="muted small">{error ?? t("Comparing the copy with {site}…", { site: copy.parent })}</p>
      ) : files.length === 0 ? (
        <p className="small">{t("No changes to merge: the copy's files match {site}.", { site: copy.parent })}</p>
      ) : (
        <>
          <p className="small">
            {t("{n} files changed in the copy.", { n: files.length })}
            {conflicts.length > 0 && ` ${t("{n} of them changed in {site} too; tick the ones to take from the copy.", { n: conflicts.length, site: copy.parent })}`}
            {changes.site_only > 0 && ` ${t("{n} files changed only in {site}; a merge keeps them.", { n: changes.site_only, site: copy.parent })}`}
          </p>
          <div className="stack tight copy-changes">
            {files.map((f) => (
              <label key={f.path} className="list-row small">
                <span className="row">
                  {f.conflict ? (
                    <input
                      type="checkbox"
                      checked={take.includes(f.path)}
                      onChange={(e) => setTake(e.target.checked ? [...take, f.path] : take.filter((p) => p !== f.path))}
                    />
                  ) : (
                    <input type="checkbox" checked disabled />
                  )}
                  <span className="mono">{f.path}</span>
                </span>
                <span className={f.conflict ? "warn" : "muted"}>
                  {f.conflict ? t("Changed in both") : label[f.what]}
                  {f.what !== "deleted" && ` · ${size(f.size)}`}
                </span>
              </label>
            ))}
          </div>
        </>
      )}
      <div className="row wrap">
        <button type="button" className="btn small ghost" disabled={busy !== null} onClick={load}>
          {t("Compare again")}
        </button>
        {ask === "merge" ? (
          <>
            <span className="warn small">{t("Copy {n} files into {site}? The files it replaces are kept, so this can be undone.", { n: going, site: copy.parent })}</span>
            <button
              type="button"
              className="btn small"
              onClick={() =>
                run(t("Merging…"), async () => {
                  const m = await api.copyMerge(copy.domain, take);
                  setUndoId(m.undo);
                  load();
                  return m.skipped > 0
                    ? t("Merged {n} files into {site}; {k} changed in both were left as they are.", { n: m.files, site: copy.parent, k: m.skipped })
                    : t("Merged {n} files into {site}.", { n: m.files, site: copy.parent });
                })
              }
            >
              {t("Merge")}
            </button>
            <button type="button" className="btn small ghost" onClick={() => setAsk(null)}>
              {t("Cancel")}
            </button>
          </>
        ) : (
          <button type="button" className="btn small" disabled={busy !== null || going === 0} onClick={() => setAsk("merge")}>
            {t("Merge into {site}", { site: copy.parent })}
          </button>
        )}
        {undoId && (
          <button
            type="button"
            className="btn small ghost"
            disabled={busy !== null}
            onClick={() =>
              run(t("Undoing…"), async () => {
                const n = await api.copyUndo(copy.domain, undoId);
                setUndoId(null);
                load();
                return t("Put back {n} files in {site}.", { n, site: copy.parent });
              })
            }
          >
            {t("Undo merge")}
          </button>
        )}
      </div>
      {copy.database && copy.parent_database && (
        <div className="row wrap">
          {ask === "database" ? (
            <>
              <span className="warn small">
                {t("Replace {db} with the copy's database {copy}? {db} is backed up first (Databases › Backups).", { db: copy.parent_database.name, copy: copy.database.name })}
              </span>
              <button
                type="button"
                className="btn small danger"
                onClick={() =>
                  run(t("Replacing the database…"), async () => {
                    const file = await api.copyMergeDatabase(copy.domain);
                    return t("{db} now holds the copy's data. The backup from before is {file}.", { db: copy.parent_database?.name ?? "", file });
                  })
                }
              >
                {t("Replace")}
              </button>
              <button type="button" className="btn small ghost" onClick={() => setAsk(null)}>
                {t("Cancel")}
              </button>
            </>
          ) : (
            <button type="button" className="btn small ghost" disabled={busy !== null} onClick={() => setAsk("database")}>
              {t("Use the copy's database in {site}…", { site: copy.parent })}
            </button>
          )}
        </div>
      )}
      <div className="row wrap danger-zone">
        {ask === "delete" ? (
          <>
            <span className="warn small">{t("Delete {copy}, its folder and its database? Changes not merged are lost.", { copy: copy.domain })}</span>
            <button
              type="button"
              className="btn small danger"
              onClick={() =>
                run(t("Deleting…"), async () => {
                  await api.copyRemove(copy.domain);
                  onGone();
                  return "";
                })
              }
            >
              {t("Delete")}
            </button>
            <button type="button" className="btn small ghost" onClick={() => setAsk(null)}>
              {t("Cancel")}
            </button>
          </>
        ) : (
          <button type="button" className="btn small ghost" disabled={busy !== null} onClick={() => setAsk("delete")}>
            {t("Delete this copy…")}
          </button>
        )}
      </div>
      {busy && <p className="muted small" role="status">{busy}</p>}
      {done && <p className="ok small" role="status">{done}</p>}
      {error && changes && (
        <p role="alert" className="error small">
          {error}
        </p>
      )}
    </div>
  );
}
