import { useEffect, useState } from "react";
import { api, errorText, type PreviewNotes, type Site } from "../lib/api";
import { useT } from "../lib/i18n";
import { useShown } from "../lib/tabLife";
import { Icon } from "./Icon";

/**
 * The site inside Stackyard, reloading when one of its files is saved.
 * The folder is watched only while this tab is shown with reload on.
 */
export function SitePreview({ site }: { site: Site }) {
  const t = useT();
  const shown = useShown();
  const [path, setPath] = useState("/");
  const [typed, setTyped] = useState("/");
  const [reloadOnSave, setReloadOnSave] = useState(true);
  const [round, setRound] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [width, setWidth] = useState<number | null>(null);
  const [notesOpen, setNotesOpen] = useState(false);
  const base = site.url.replace(/\/+$/, "");
  const url = `${base}${path.startsWith("/") ? path : `/${path}`}`;

  useEffect(() => {
    if (!shown || !reloadOnSave) return;
    let off: (() => void) | undefined;
    let cancelled = false;
    api
      .previewWatch(site.domain, true)
      .catch((e) => setError(errorText(e)));
    api
      .onSiteFilesChanged((domain) => {
        if (domain === site.domain) setRound((n) => n + 1);
      })
      .then((u) => (cancelled ? u() : (off = u)));
    return () => {
      cancelled = true;
      off?.();
      void api.previewWatch(site.domain, false).catch(() => {});
    };
  }, [shown, reloadOnSave, site.domain]);

  return (
    <div className="stack site-preview">
      <form
        className="row wrap"
        onSubmit={(e) => {
          e.preventDefault();
          setPath(typed.trim() || "/");
          setRound((n) => n + 1);
        }}
      >
        <span className="input-affix grow">
          <span className="mono muted">{base}</span>
          <input
            className="mono"
            value={typed}
            aria-label={t("Page")}
            spellCheck={false}
            onChange={(e) => setTyped(e.target.value)}
          />
        </span>
        <button type="submit" className="btn small">
          {t("Go")}
        </button>
        <button type="button" className="btn small" onClick={() => setRound((n) => n + 1)}>
          {t("Reload")}
        </button>
        <select
          aria-label={t("Width")}
          value={width ?? 0}
          onChange={(e) => setWidth(Number(e.target.value) || null)}
        >
          <option value={0}>{t("Full width")}</option>
          <option value={390}>{t("Phone (390)")}</option>
          <option value={820}>{t("Tablet (820)")}</option>
        </select>
        <label className="row small">
          <input type="checkbox" checked={reloadOnSave} onChange={(e) => setReloadOnSave(e.target.checked)} />
          {t("Reload when a file is saved")}
        </label>
        <button type="button" className="btn small ghost" onClick={() => api.openLink(url)}>
          {t("Open in browser")}
        </button>
        <button
          type="button"
          className={`btn small${notesOpen ? " primary" : ""}`}
          aria-pressed={notesOpen}
          onClick={() => setNotesOpen((o) => !o)}
        >
          {t("Notes for AI")}
        </button>
      </form>
      {error && <p className="error small">{error}</p>}
      <div className={notesOpen ? "preview-body with-notes" : "preview-body"}>
        {shown && (
          <div className="preview-frame" style={width ? { maxWidth: width } : undefined}>
            <iframe key={`${url}#${round}`} src={url} title={t("Preview of {site}", { site: site.domain })} />
          </div>
        )}
        {notesOpen && <NotesPanel site={site} page={path.startsWith("/") ? path : `/${path}`} />}
      </div>
    </div>
  );
}

/**
 * Changes to ask an AI coding tool for, each tied to a page of the site.
 * They are kept in the project's `.stackyard-requests.md`, which the
 * site's AGENTS.md points the tool to.
 */
function NotesPanel({ site, page }: { site: Site; page: string }) {
  const t = useT();
  const [notes, setNotes] = useState<PreviewNotes | null>(null);
  const [text, setText] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .previewNotes(site.domain)
      .then(setNotes)
      .catch((e) => setError(errorText(e)));
  }, [site.domain]);

  const save = async (requests: PreviewNotes["requests"]) => {
    setError(null);
    try {
      setNotes(await api.previewNotesSave(site.domain, requests));
    } catch (e) {
      setError(errorText(e));
    }
  };
  const act = async (work: () => Promise<string | void>) => {
    setError(null);
    setMessage(null);
    try {
      const said = await work();
      if (said) setMessage(said);
    } catch (e) {
      setError(errorText(e));
    }
  };
  const requests = notes?.requests ?? [];
  const open = requests.filter((r) => !r.done).length;

  return (
    <aside className="preview-notes stack" aria-label={t("Notes for AI")}>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          const typed = text.trim();
          if (!typed) return;
          setText("");
          void save([...requests, { page, text: typed, done: false }]);
        }}
      >
        <label className="stack small">
          {t("What should change on {page}?", { page })}
          <textarea rows={3} value={text} onChange={(e) => setText(e.target.value)} />
        </label>
        <div className="row">
          <button type="submit" className="btn small primary" disabled={!text.trim()}>
            {t("Add note")}
          </button>
        </div>
      </form>
      {requests.length === 0 ? (
        <p className="muted small">{t("No notes yet. Each one is tied to the page shown.")}</p>
      ) : (
        <ul className="preview-note-list">
          {requests.map((r, i) => (
            <li key={`${i}-${r.page}-${r.text}`} className={r.done ? "done" : undefined}>
              <label className="row small grow">
                <input
                  type="checkbox"
                  checked={r.done}
                  onChange={(e) => void save(requests.map((x, j) => (j === i ? { ...x, done: e.target.checked } : x)))}
                />
                <span>
                  <span className="mono muted">{r.page}</span> {r.text}
                </span>
              </label>
              <button
                type="button"
                className="icon-btn"
                title={t("Remove")}
                aria-label={t("Remove")}
                onClick={() => void save(requests.filter((_, j) => j !== i))}
              >
                <Icon name="close" />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="row wrap preview-note-actions">
        <button
          type="button"
          className="btn small"
          disabled={open === 0}
          onClick={() =>
            void act(async () => {
              await navigator.clipboard.writeText(notes?.prompt ?? "");
              return t("Copied {n} open notes as a prompt.", { n: open });
            })
          }
        >
          {t("Copy as prompt")}
        </button>
        <button
          type="button"
          className="btn small"
          onClick={() =>
            void act(async () => {
              await api.openAiTool("claude", site.path);
              return t("Claude Code opened in this site's folder. Ask it to do the open notes.");
            })
          }
        >
          {t("Open Claude Code here")}
        </button>
        <button
          type="button"
          className="btn small ghost"
          onClick={() =>
            void act(async () => {
              const file = await api.agentsWrite(site.domain);
              setNotes(await api.previewNotes(site.domain));
              return t("Saved {file}", { file });
            })
          }
        >
          {notes?.agents ? t("Update AGENTS.md") : t("Write AGENTS.md")}
        </button>
      </div>
      <p className="muted small">
        {t("AGENTS.md tells AI coding tools this site's local address, versions and database. Stackyard changes only its own part, and keeps it and the notes out of pushes to live servers.")}
      </p>
      {message && <p className="small">{message}</p>}
      {error && <p className="error small">{error}</p>}
    </aside>
  );
}
