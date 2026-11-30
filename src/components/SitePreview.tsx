import { useEffect, useState } from "react";
import { api, errorText, type Site } from "../lib/api";
import { useT } from "../lib/i18n";
import { useShown } from "../lib/tabLife";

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
      </form>
      {error && <p className="error small">{error}</p>}
      {shown && (
        <div className="preview-frame" style={width ? { maxWidth: width } : undefined}>
          <iframe key={`${url}#${round}`} src={url} title={t("Preview of {site}", { site: site.domain })} />
        </div>
      )}
    </div>
  );
}
