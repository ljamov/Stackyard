import { useCallback, useEffect, useState } from "react";
import { api, errorText, type UploadIgnore } from "../lib/api";
import { openTab } from "../lib/layout";

const listeners = new Set<() => void>();
/** Tells every open ignore list that it changed somewhere else. */
function changed() {
  listeners.forEach((l) => l());
}

/** The ignore list as it applies to `site` (or the list for every site), kept up to date. */
export function useUploadIgnore(site: string | null) {
  const [data, setData] = useState<UploadIgnore | null>(null);
  const [error, setError] = useState<string | null>(null);
  const reload = useCallback(() => {
    api
      .uploadIgnore(site)
      .then((d) => {
        setData(d);
        setError(null);
      })
      .catch((e) => setError(errorText(e)));
  }, [site]);
  useEffect(() => {
    reload();
    listeners.add(reload);
    return () => {
      listeners.delete(reload);
    };
  }, [reload]);
  return { data, error, setData, setError };
}

/** Adds paths to a site's own ignore list. */
export async function ignoreForSite(site: string, paths: string[]) {
  const now = await api.uploadIgnore(site);
  const list = [...now.site.filter((p) => !paths.includes(`!${p}`))];
  for (const p of paths) if (!now.used.includes(p) && !list.includes(p)) list.push(p);
  await api.setSiteUploadIgnore(site, list);
  changed();
}

const lines = (text: string) =>
  text
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);

function Shown({ list, max = 10 }: { list: string[]; max?: number }) {
  const shown = list.slice(0, max);
  return (
    <span className="ignore-chips">
      {shown.map((p) => (
        <code key={p} className="ignore-chip">
          {p}
        </code>
      ))}
      {list.length > shown.length && <span className="muted small">and {list.length - shown.length} more</span>}
    </span>
  );
}

/** What the ignore list left out of a compare, with a way to change it. */
export function IgnoredNote({ ignored, site, onEdit }: { ignored: string[]; site: string; onEdit?: () => void }) {
  if (ignored.length === 0) return null;
  return (
    <div className="row wrap centered ignore-note">
      <span className="muted small">Left out by the ignore list:</span>
      <Shown list={ignored} max={8} />
      {onEdit ? (
        <button type="button" className="link small" onClick={onEdit}>
          Change what's ignored
        </button>
      ) : (
        <span className="muted small">(change it under Servers & Git › Servers › Ignore list for {site})</span>
      )}
    </div>
  );
}

/**
 * A site's ignore list: names from the list for every site can be switched
 * off for this site, and the site can leave out more of its own.
 */
export function SiteIgnoreList({ site, open, onOpen }: { site: string; open: boolean; onOpen: (open: boolean) => void }) {
  const { data, error, setData, setError } = useUploadIgnore(site);
  const [off, setOff] = useState<Set<string>>(new Set());
  const [extra, setExtra] = useState("");
  const [saving, setSaving] = useState(false);
  const [gitNote, setGitNote] = useState<string | null>(null);

  async function fromGitignore() {
    if (!data) return;
    try {
      const found = await api.siteGitignore(site);
      const have = new Set([...data.all.filter((p) => !off.has(p)), ...lines(extra)]);
      const added = found.filter((p) => !have.has(p));
      if (added.length) setExtra([...lines(extra), ...added].join("\n"));
      setGitNote(
        found.length === 0
          ? "No .gitignore in the site's folder, or nothing in it the list can use."
          : added.length === 0
            ? "Everything usable in .gitignore is on the list already."
            : `Added ${added.length} from .gitignore. Save to keep them.`,
      );
    } catch (e) {
      setError(errorText(e));
    }
  }

  useEffect(() => {
    if (!data || !open) return;
    setOff(new Set(data.site.filter((p) => p.startsWith("!")).map((p) => p.slice(1))));
    setExtra(data.site.filter((p) => !p.startsWith("!")).join("\n"));
  }, [data, open]);

  async function save() {
    if (!data) return;
    setSaving(true);
    try {
      const list = [...data.all.filter((p) => off.has(p)).map((p) => `!${p}`), ...lines(extra)];
      setData(await api.setSiteUploadIgnore(site, list));
      setError(null);
      changed();
      onOpen(false);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  }

  if (!data) return error ? <p className="error small">{error}</p> : null;
  const own = data.site.filter((p) => !p.startsWith("!"));
  return (
    <section className="card stack tight ignore-list" aria-label="Ignore list">
      <div className="row between wrap centered">
        <div className="stack tight">
          <h3>Ignore list</h3>
          <span className="muted small">
            Never uploaded or downloaded: {data.used.length} names, such as AI tool folders (.claude, .skills, .impeccable),
            .git, node_modules and .env files.
            {own.length > 0 && ` ${own.length} added for this site.`}
          </span>
        </div>
        <button type="button" className="btn small" aria-expanded={open} onClick={() => onOpen(!open)}>
          {open ? "Close" : "Edit"}
        </button>
      </div>
      {!open && <Shown list={data.used} max={14} />}
      {open && (
        <div className="stack">
          <div className="stack tight">
            <span className="small">
              From the list for every site. Click a name to upload it for this site after all.
            </span>
            <div className="ignore-chips" role="group" aria-label="Names left out for every site">
              {data.all.map((p) => {
                const on = !off.has(p);
                return (
                  <button
                    key={p}
                    type="button"
                    className={`ignore-chip toggle${on ? "" : " off"}`}
                    aria-pressed={on}
                    title={on ? `${p} is left out; click to upload it for this site` : `${p} is uploaded for this site; click to leave it out again`}
                    onClick={() => {
                      const next = new Set(off);
                      if (on) next.add(p);
                      else next.delete(p);
                      setOff(next);
                    }}
                  >
                    {p}
                  </button>
                );
              })}
            </div>
            <button type="button" className="link small self-start" onClick={() => openTab("Settings")}>
              Change the list for every site in Settings
            </button>
          </div>
          <div className="field">
            <label htmlFor={`ignore-${site}`}>Also leave out for this site, one per line</label>
            <textarea
              id={`ignore-${site}`}
              className="mono"
              rows={4}
              value={extra}
              placeholder={"wp-content/uploads/videos\n*.zip\nnotes"}
              onChange={(e) => setExtra(e.target.value)}
            />
            <span className="muted small">
              A name (like <code>notes</code> or <code>*.zip</code>) matches anywhere; a path with / (like{" "}
              <code>wp-content/uploads/videos</code>) matches from the top of the site's folder.
            </span>
            <div className="row wrap centered">
              <button type="button" className="btn small ghost" onClick={fromGitignore}>
                Add from .gitignore
              </button>
              {gitNote && <span className="muted small">{gitNote}</span>}
            </div>
          </div>
          {error && (
            <p className="error small" role="alert">
              {error}
            </p>
          )}
          <div className="row">
            <button type="button" className="btn small primary" disabled={saving} onClick={save}>
              {saving ? "Saving…" : "Save"}
            </button>
            <button type="button" className="btn small ghost" disabled={saving} onClick={() => onOpen(false)}>
              Cancel
            </button>
          </div>
        </div>
      )}
    </section>
  );
}

/** Settings: the ignore list for every site. */
export function IgnoreSettings() {
  const { data, error, setData, setError } = useUploadIgnore(null);
  const [draft, setDraft] = useState("");
  const [saved, setSaved] = useState(false);
  useEffect(() => {
    if (data) setDraft(data.all.join("\n"));
  }, [data]);

  async function save(list: string[] | null) {
    try {
      setData(await api.setUploadIgnore(list, null));
      setError(null);
      setSaved(true);
      changed();
    } catch (e) {
      setError(errorText(e));
    }
  }

  const dirty = data !== null && draft.trim() !== data.all.join("\n");
  return (
    <section aria-labelledby="ignore-h" className="card stack">
      <h2 id="ignore-h">Ignore list</h2>
      <p className="muted small">
        Files and folders that never go to a server or come back from one: Upload and Download in Servers, and pushing or
        pulling a live WordPress site. Each site can add its own, or upload one of these after all, under Servers & Git ›
        Servers.
      </p>
      <div className="field">
        <label htmlFor="s-ignore">Left out for every site, one per line</label>
        <textarea
          id="s-ignore"
          className="mono"
          rows={10}
          value={draft}
          disabled={!data}
          onChange={(e) => {
            setDraft(e.target.value);
            setSaved(false);
          }}
        />
        <span className="muted small">
          A name (like <code>.claude</code> or <code>*.log</code>) matches anywhere; a path with / (like{" "}
          <code>storage/logs</code>) matches from the top of the site's folder. Lines starting with # are notes.
        </span>
      </div>
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      <div className="row wrap centered">
        <button type="button" className="btn small primary" disabled={!dirty} onClick={() => save(lines(draft))}>
          Save
        </button>
        {data?.changed && (
          <button type="button" className="btn small ghost" onClick={() => save(null)}>
            Put the defaults back
          </button>
        )}
        {saved && !dirty && <span className="ok small">Saved.</span>}
      </div>
    </section>
  );
}
