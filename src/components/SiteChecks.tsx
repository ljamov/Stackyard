import { useEffect, useState } from "react";
import { api, errorText, type Site, type SiteCheckReport } from "../lib/api";
import { useT } from "../lib/i18n";
import { useBusy } from "../lib/tabLife";

/** Broken links, slow pages and SEO gaps, and a plain-HTML export. */
export function SiteChecks({ site }: { site: Site }) {
  const t = useT();
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [at, setAt] = useState<{ url: string; pages: number } | null>(null);
  const [report, setReport] = useState<SiteCheckReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const off = api.onSiteCheckProgress((p) => {
      if (p.site === site.domain) setAt({ url: p.url, pages: p.pages });
    });
    return () => void off.then((f) => f());
  }, [site.domain]);

  async function run(label: string, work: () => Promise<SiteCheckReport | null>) {
    setBusy(label);
    setError(null);
    setAt(null);
    try {
      const r = await work();
      if (r) setReport(r);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
      setAt(null);
    }
  }

  const noted = report?.pages.filter((p) => p.notes.length > 0) ?? [];
  const slowest = report?.pages.length ? Math.max(...report.pages.map((p) => p.ms)) : 0;

  return (
    <div className="stack">
      <p className="muted small">
        {t(
          "Follows the site's own links from its start page (up to 200 pages), like a visitor, while the web server runs. Links to other sites are checked once each.",
        )}
      </p>
      <div className="row wrap">
        <button
          type="button"
          className="btn primary"
          disabled={busy !== null}
          onClick={() => run(t("Checking…"), () => api.siteCheck(site.domain))}
        >
          {t("Check links, speed and SEO")}
        </button>
        <button
          type="button"
          className="btn"
          disabled={busy !== null}
          onClick={() =>
            run(t("Saving pages…"), async () => {
              const dest = await api.pickFolder(t("Pick a new or empty folder for the HTML files"));
              return dest ? api.siteExportStatic(site.domain, dest) : null;
            })
          }
        >
          {t("Export as plain HTML…")}
        </button>
      </div>
      {busy && (
        <p className="muted small">
          {busy} {at && <span className="mono">{t("page {n}: {url}", { n: at.pages, url: at.url })}</span>}
        </p>
      )}
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {report?.exported && (
        <p className="notice small" role="status">
          {t("Saved {n} files to {folder}. Open index.html there, or put the folder on any web host.", {
            n: report.files,
            folder: report.exported,
          })}
        </p>
      )}
      {report && (
        <div className="stack">
          <p className="small">
            {t("{pages} pages checked, {broken} broken links, {noted} pages with notes. Slowest answer: {ms} ms.", {
              pages: report.pages.length,
              broken: report.broken.length,
              noted: noted.length,
              ms: slowest,
            })}
            {report.cut ? ` ${t("The site has more pages than were checked.")}` : ""}
          </p>
          {report.broken.length > 0 && (
            <details open>
              <summary className="small strong">{t("Broken links ({n})", { n: report.broken.length })}</summary>
              {report.broken.map((b) => (
                <div key={`${b.url} ${b.on}`} className="list-row small">
                  <span className="mono" style={{ wordBreak: "break-all" }}>
                    {b.url}
                  </span>
                  <span className="muted">
                    {b.status ? b.status : b.error} · {t("on {page}", { page: b.on.replace(report.start, "/") || "/" })}
                  </span>
                </div>
              ))}
            </details>
          )}
          {noted.length > 0 && (
            <details open>
              <summary className="small strong">{t("Pages with notes ({n})", { n: noted.length })}</summary>
              {noted.map((p) => (
                <div key={p.url} className="stack small check-page">
                  <span>
                    <button type="button" className="link mono" onClick={() => api.openLink(p.url)}>
                      {p.url.replace(report.start, "/") || "/"}
                    </button>{" "}
                    <span className="muted">
                      {p.title ?? t("(no title)")} · {p.ms} ms · {Math.round(p.bytes / 1024)} KB
                    </span>
                  </span>
                  <ul>
                    {p.notes.map((n) => (
                      <li key={n}>{n}</li>
                    ))}
                  </ul>
                </div>
              ))}
            </details>
          )}
        </div>
      )}
    </div>
  );
}
