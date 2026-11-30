import { useEffect, useState } from "react";
import { api, errorText, type Blueprint, type Site } from "../lib/api";
import { useT } from "../lib/i18n";
import { useBusy } from "../lib/tabLife";

function size(bytes: number) {
  if (bytes < 1024 ** 3) return `${Math.max(0.1, bytes / 1024 ** 2).toFixed(1)} MB`;
  return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
}

type Changed = (domain?: string) => void;

/** Duplicate the site, save it as a blueprint, or (WordPress) start the database afresh. */
export function SiteCopies({ site, onChanged }: { site: Site; onChanged: Changed }) {
  const t = useT();
  const [copyName, setCopyName] = useState(`${site.name}-copy`);
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [blueprints, setBlueprints] = useState<Blueprint[]>([]);
  const [resetAsk, setResetAsk] = useState(false);
  const wordpress = site.framework === "WordPress" || site.framework === "WooCommerce";
  useEffect(() => {
    api.listBlueprints().then(setBlueprints).catch(() => setBlueprints([]));
  }, []);

  async function run(label: string, work: () => Promise<string>) {
    setBusy(label);
    setDone(null);
    setError(null);
    try {
      setDone(await work());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  return (
    <section className="stack site-copies" aria-label={t("Copies")}>
      <span className="strong">{t("Copies and blueprints")}</span>
      <form
        className="row wrap"
        onSubmit={(e) => {
          e.preventDefault();
          void run(t("Duplicating…"), async () => {
            const made = await api.duplicateSite(site.domain, copyName.trim());
            onChanged();
            return [t("Made {domain}, with its own folder and database.", { domain: made.domain }), ...made.notes].join(" ");
          });
        }}
      >
        <label className="small" htmlFor={`dup-${site.domain}`}>
          {t("Duplicate as")}
        </label>
        <input id={`dup-${site.domain}`} className="mono" value={copyName} onChange={(e) => setCopyName(e.target.value)} />
        <button type="submit" className="btn small" disabled={busy !== null || !copyName.trim()}>
          {busy === t("Duplicating…") ? busy : t("Duplicate")}
        </button>
      </form>
      <form
        className="row wrap"
        onSubmit={(e) => {
          e.preventDefault();
          void run(t("Saving the blueprint…"), async () => {
            const b = await api.saveBlueprint(site.domain, title.trim());
            setBlueprints(await api.listBlueprints());
            setTitle("");
            return t("Saved the blueprint {name} ({size}). New sites can start from it in New project.", { name: b.name, size: size(b.size) });
          });
        }}
      >
        <label className="small" htmlFor={`bp-${site.domain}`}>
          {t("Save as blueprint")}
        </label>
        <input id={`bp-${site.domain}`} placeholder={t("Name, e.g. Shop starter")} value={title} onChange={(e) => setTitle(e.target.value)} />
        <button type="submit" className="btn small" disabled={busy !== null || !title.trim()}>
          {busy === t("Saving the blueprint…") ? busy : t("Save")}
        </button>
      </form>
      {blueprints.length > 0 && (
        <details className="small">
          <summary>{t("Blueprints ({n})", { n: blueprints.length })}</summary>
          {blueprints.map((b) => (
            <div key={b.id} className="list-row">
              <span>
                {b.name} <span className="muted">· {b.runtime} · {size(b.size)}</span>
              </span>
              <button
                type="button"
                className="btn small ghost"
                onClick={() =>
                  api
                    .removeBlueprint(b.id)
                    .then(setBlueprints)
                    .catch((e) => setError(errorText(e)))
                }
              >
                {t("Delete")}
              </button>
            </div>
          ))}
        </details>
      )}
      {wordpress && (
        <div className="row wrap">
          {resetAsk ? (
            <>
              <span className="warn small">
                {t("Empty the WordPress database so its install page starts afresh? Files, plugins and uploads stay, and Stackyard backs up the site first.")}
              </span>
              <button
                type="button"
                className="btn small danger"
                disabled={busy !== null}
                onClick={() => {
                  setResetAsk(false);
                  void run(t("Resetting…"), async () => {
                    const file = await api.resetWordpress(site.domain);
                    onChanged();
                    return t("WordPress starts afresh. The backup from before is {file}.", { file });
                  });
                }}
              >
                {t("Reset")}
              </button>
              <button type="button" className="btn small ghost" onClick={() => setResetAsk(false)}>
                {t("Cancel")}
              </button>
            </>
          ) : (
            <button type="button" className="btn small ghost" disabled={busy !== null} onClick={() => setResetAsk(true)}>
              {busy === t("Resetting…") ? busy : t("Reset WordPress to a fresh install…")}
            </button>
          )}
        </div>
      )}
      {busy && <p className="muted small">{busy}</p>}
      {done && (
        <p className="notice small" role="status">
          {done}
        </p>
      )}
      {error && (
        <p role="alert" className="error small">
          {error}
        </p>
      )}
    </section>
  );
}

/** A new name for the site (shop.stack → store.stack); WordPress's database follows. */
export function ChangeAddress({ site, onChanged }: { site: Site; onChanged: Changed }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [name, setName] = useState(site.name);
  const [busy, setBusy] = useState(false);
  useBusy(busy);
  const [error, setError] = useState<string | null>(null);
  const [notes, setNotes] = useState<string[]>([]);
  useEffect(() => setName(site.name), [site.name]);
  if (site.parked || !site.address) return null;
  const ending = site.domain.slice(site.name.length);
  if (!open) {
    return (
      <div className="row wrap change-address">
        <span className="small muted">{t("Address")}</span>
        <span className="mono small">{site.domain}</span>
        <button type="button" className="btn small ghost" onClick={() => setOpen(true)}>
          {t("Change address…")}
        </button>
        {notes.length > 0 && <span className="warn small">{notes.join(" ")}</span>}
      </div>
    );
  }
  return (
    <form
      className="stack change-address"
      onSubmit={async (e) => {
        e.preventDefault();
        setBusy(true);
        try {
          const made = await api.changeSiteAddress(site.domain, name.trim());
          setNotes(made.notes);
          setError(null);
          setOpen(false);
          onChanged(made.domain);
        } catch (err) {
          setError(errorText(err));
        } finally {
          setBusy(false);
        }
      }}
    >
      <div className="row wrap">
        <label className="small" htmlFor={`addr-${site.domain}`}>
          {t("New address")}
        </label>
        <span className="input-affix">
          <input id={`addr-${site.domain}`} className="mono" value={name} onChange={(e) => setName(e.target.value)} autoFocus />
          <span className="mono muted">{ending}</span>
        </span>
        <button type="submit" className="btn small primary" disabled={busy || !name.trim() || name.trim() === site.name}>
          {busy ? t("Changing…") : t("Change")}
        </button>
        <button type="button" className="btn small ghost" onClick={() => setOpen(false)}>
          {t("Cancel")}
        </button>
      </div>
      <p className="muted small">
        {t("Links to the old address stop working. A WordPress site's database is changed to the new address; a backup of it is kept in Databases.")}
      </p>
      {error && (
        <p role="alert" className="error small">
          {error}
        </p>
      )}
    </form>
  );
}
