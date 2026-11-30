import { useState } from "react";
import { api, errorText, type HtaccessReport } from "../lib/api";
import { useT } from "../lib/i18n";

/** "Use the rules in .htaccess files", with what converts and what doesn't. */
export function HtaccessRules({ domain, on, onChange }: { domain: string; on: boolean; onChange: (on: boolean) => void }) {
  const t = useT();
  const [report, setReport] = useState<HtaccessReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="field htaccess">
      <label className="row centered">
        <input type="checkbox" checked={on} onChange={(e) => onChange(e.target.checked)} />
        <span>{t("Use the rules in .htaccess files")}</span>
      </label>
      <span className="muted small">
        {t("Redirects, headers and private folders from Apache's .htaccess files are turned into the web server's own rules. Takes effect when you save.")}{" "}
        <button
          type="button"
          className="link"
          onClick={() =>
            api
              .htaccessReport(domain)
              .then((r) => {
                setReport(r);
                setError(null);
              })
              .catch((e) => setError(errorText(e)))
          }
        >
          {t("See what converts")}
        </button>
      </span>
      {report && (
        <div className="stack tight small htaccess-report">
          {report.files.length === 0 ? (
            <span className="muted">{t("This site has no .htaccess files.")}</span>
          ) : (
            <>
              <span className="muted">{t("Read: {files}", { files: report.files.join(", ") })}</span>
              {report.done.map((d) => (
                <span key={d}>✓ {d}</span>
              ))}
              {report.left.length > 0 && <span className="strong">{t("Not converted ({n})", { n: report.left.length })}</span>}
              {report.left.map((l) => (
                <span key={l} className="mono warn">
                  {l}
                </span>
              ))}
            </>
          )}
        </div>
      )}
      {error && <span className="error small">{error}</span>}
    </div>
  );
}
