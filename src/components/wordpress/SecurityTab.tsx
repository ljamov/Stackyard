import { useEffect, useState } from "react";
import { errorText, type Site } from "../../lib/api";
import { useT } from "../../lib/i18n";
import { wp, type WpSecurityReport } from "../../lib/wordpress";
import { ExternalLink } from "../ExternalLink";
import { when } from "./Merge";

const KIND = { core: "WordPress", plugin: "Plugin", theme: "Theme" } as const;

/**
 * Plugin security check: the WordPress version, plugins and themes this
 * site has, with the known vulnerabilities of the versions installed and
 * the version that fixes each, from a free public database.
 */
export function SecurityTab({ site }: { site: Site }) {
  const t = useT();
  const [report, setReport] = useState<WpSecurityReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function run(fresh: boolean) {
    setBusy(true);
    setError(null);
    try {
      setReport(await wp.securityCheck(site.domain, fresh));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => {
    void run(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [site.domain]);

  const risky = report?.findings.filter((f) => f.holes.length > 0 || f.closed) ?? [];
  const holes = risky.reduce((n, f) => n + f.holes.length, 0);
  const failed = report?.findings.filter((f) => f.error) ?? [];
  return (
    <div className="stack">
      <div className="row wrap between centered">
        <div className="stack tight">
          <strong>
            {!report
              ? t("Checking for known vulnerabilities…")
              : holes > 0
                ? risky.filter((f) => f.holes.length).length === 1
                  ? t("{count} known vulnerabilities in {name}", { count: holes, name: risky.find((f) => f.holes.length)!.name })
                  : t("{count} known vulnerabilities in {items} plugins and themes", { count: holes, items: risky.filter((f) => f.holes.length).length })
                : t("No known vulnerabilities in the installed versions")}
          </strong>
          {report && (
            <span className="muted small">
              {t("{count} checked · {date} · data from {source}", {
                count: report.findings.length,
                date: when(report.checked_at),
                source: report.source,
              })}
            </span>
          )}
        </div>
        <button type="button" className="btn small" disabled={busy} onClick={() => void run(true)}>
          {busy ? t("Checking…") : t("Check again")}
        </button>
      </div>
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {risky.map((f) => (
        <article key={`${f.kind}-${f.slug}`} className="card stack tight security-item">
          <div className="row wrap between centered">
            <span>
              <span className="muted small">{KIND[f.kind]}</span> <strong>{f.name}</strong> <span className="mono small">{f.version}</span>
            </span>
            {f.closed && <span className="warn small">{t("Closed on WordPress.org: replace it")}</span>}
          </div>
          {f.holes.map((h, i) => (
            <div key={i} className="row wrap between security-hole" data-severity={h.severity}>
              <span className="small">
                <span className="security-badge">{h.severity}</span> {h.title}
                {h.link && (
                  <>
                    {" "}
                    <ExternalLink url={h.link} className="small" />
                  </>
                )}
              </span>
              <span className="small strong">
                {h.unfixed ? t("No fix yet: switch it off") : h.fixed_in ? t("Fixed in {version}", { version: h.fixed_in }) : t("Update to the newest version")}
              </span>
            </div>
          ))}
        </article>
      ))}
      {report && risky.length === 0 && (
        <p className="muted small">
          {t("Checked: {list}", { list: report.findings.filter((f) => !f.error).map((f) => `${f.name} ${f.version}`).join(", ") })}
        </p>
      )}
      {failed.length > 0 && (
        <p className="warn small">{t("Could not check {list}: {why}", { list: failed.map((f) => f.name).join(", "), why: failed[0].error ?? "" })}</p>
      )}
    </div>
  );
}
