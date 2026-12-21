import { useState } from "react";
import { errorText } from "../../lib/api";
import { useT } from "../../lib/i18n";
import { useBusy } from "../../lib/tabLife";
import { wp, type WpLookPage } from "../../lib/wordpress";
import { ExternalLink } from "../ExternalLink";

const pagesKey = (domain: string) => `stackyard.look.${domain}`;

/**
 * Look before push: pictures of this copy's pages next to the live site's,
 * with what differs marked, so a push is checked by eye before it goes out.
 * The pages to look at are remembered per site.
 */
export function LookBeforePush({ domain }: { domain: string }) {
  const t = useT();
  const [pages, setPages] = useState(() => localStorage.getItem(pagesKey(domain)) ?? "/");
  const [result, setResult] = useState<WpLookPage[] | null>(null);
  const [busy, setBusy] = useState(false);
  useBusy(busy);
  const [error, setError] = useState<string | null>(null);
  const [view, setView] = useState<"marked" | "side">("marked");

  async function look() {
    const list = pages
      .split(/[\n,]+/)
      .map((p) => p.trim())
      .filter(Boolean);
    localStorage.setItem(pagesKey(domain), list.join("\n") || "/");
    setBusy(true);
    setError(null);
    try {
      setResult(await wp.lookBeforePush(domain, list));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <details className="look">
      <summary className="small">{t("Look before push")}</summary>
      <div className="stack">
        <p className="muted small">
          {t("Takes pictures of these pages on {site} and on the live site, and marks in red what differs. One page per line.", { site: domain })}
        </p>
        <div className="row wrap bottom">
          <textarea
            className="mono grow"
            rows={Math.min(6, Math.max(2, pages.split("\n").length))}
            aria-label={t("Pages to look at")}
            placeholder={"/\n/shop/\n/contact/"}
            value={pages}
            onChange={(e) => setPages(e.target.value)}
          />
          <button type="button" className="btn" disabled={busy} onClick={() => void look()}>
            {busy ? t("Taking pictures…") : result ? t("Look again") : t("Take pictures")}
          </button>
        </div>
        {error && (
          <p className="error small" role="alert">
            {error}
          </p>
        )}
        {result && result.length > 0 && (
          <div className="row" role="radiogroup" aria-label={t("How to show")}>
            <label className="row small">
              <input type="radio" checked={view === "marked"} onChange={() => setView("marked")} />
              {t("Differences marked")}
            </label>
            <label className="row small">
              <input type="radio" checked={view === "side"} onChange={() => setView("side")} />
              {t("Side by side")}
            </label>
          </div>
        )}
        {result?.map((p) => (
          <article key={p.path} className="stack tight look-page">
            <div className="row wrap between centered">
              <strong className="mono small">{p.path}</strong>
              {p.changed !== null && (
                <span className={`small ${p.changed > 0 ? "warn" : "muted"}`}>
                  {p.changed === 0
                    ? t("Looks the same as live")
                    : t("{share}% differs from live", { share: Math.max(1, Math.round(p.changed * 100)) })}
                </span>
              )}
            </div>
            {p.error && <p className="error small">{p.error}</p>}
            {view === "marked" && p.marked && (
              <figure className="look-shot">
                <img src={p.marked} alt={t("{page} on {site}, with what differs from live marked", { page: p.path, site: domain })} />
                <figcaption className="small muted">
                  <ExternalLink url={p.local_url} className="mono small" />
                </figcaption>
              </figure>
            )}
            {view === "side" && p.local && p.live && (
              <div className="look-side">
                <figure className="look-shot">
                  <img src={p.local} alt={t("{page} on {site}", { page: p.path, site: domain })} />
                  <figcaption className="small muted">
                    {t("This copy")} · <ExternalLink url={p.local_url} className="mono small" />
                  </figcaption>
                </figure>
                <figure className="look-shot">
                  <img src={p.live} alt={t("{page} on the live site", { page: p.path })} />
                  <figcaption className="small muted">
                    {t("Live")} · <ExternalLink url={p.live_url} className="mono small" />
                  </figcaption>
                </figure>
              </div>
            )}
          </article>
        ))}
      </div>
    </details>
  );
}
