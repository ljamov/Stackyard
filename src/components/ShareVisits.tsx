import { useCallback, useEffect, useState } from "react";
import { api, errorText, type ShareVisit, type WebhookReply } from "../lib/api";
import { useT } from "../lib/i18n";
import { useActive } from "../lib/tabLife";

function size(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
}

const statusClass = (status: number) => (status >= 500 ? "error" : status >= 400 ? "warn" : "ok");

/** Every visit through the site's public link, live, with its headers and Send again. */
export function ShareVisits({ domain }: { domain: string }) {
  const t = useT();
  const shown = useActive();
  const [visits, setVisits] = useState<ShareVisit[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  const [replies, setReplies] = useState<Record<string, WebhookReply | string>>({});
  const reload = useCallback(() => {
    api.shareVisits(domain).then(setVisits).catch(() => {});
  }, [domain]);
  useEffect(() => {
    if (!shown) return;
    reload();
    const timer = setInterval(reload, 2000);
    return () => clearInterval(timer);
  }, [shown, reload]);

  async function replay(id: string) {
    setReplies((r) => ({ ...r, [id]: t("Sending…") }));
    try {
      const reply = await api.shareVisitReplay(domain, id);
      setReplies((r) => ({ ...r, [id]: reply }));
    } catch (e) {
      setReplies((r) => ({ ...r, [id]: errorText(e) }));
    }
  }

  return (
    <section className="stack share-visits" aria-label={t("Visits through the link")}>
      <div className="row">
        <span className="strong grow">{t("Visits through the link")}</span>
        {visits.length > 0 && (
          <button
            type="button"
            className="btn small ghost"
            onClick={() =>
              api
                .shareVisitsClear(domain)
                .then(() => setVisits([]))
                .catch(() => {})
            }
          >
            {t("Clear")}
          </button>
        )}
      </div>
      {visits.length === 0 ? (
        <p className="muted small">{t("Every page, file and API call someone opens through the link shows here as it happens. Visits from this computer don't.")}</p>
      ) : (
        <div className="stack tight">
          {visits.map((v) => {
            const reply = replies[v.id];
            return (
              <div key={v.id} className="share-visit">
                <button type="button" className="share-visit-row" aria-expanded={open === v.id} onClick={() => setOpen(open === v.id ? null : v.id)}>
                  <span className="mono muted">{new Date(v.time).toLocaleTimeString()}</span>
                  <span className="mono strong">{v.method}</span>
                  <span className="mono share-visit-uri" title={v.uri}>
                    {v.uri}
                  </span>
                  <span className={`mono ${statusClass(v.status)}`}>{v.status}</span>
                  <span className="mono muted">{Math.round(v.duration_ms)} ms</span>
                  <span className="mono muted">{size(v.size)}</span>
                </button>
                {open === v.id && (
                  <div className="stack tight share-visit-detail">
                    {v.ip && <span className="small muted">{t("From {ip}", { ip: v.ip })}</span>}
                    <pre className="mono small problem-detail">
                      {Object.entries(v.headers)
                        .map(([k, val]) => `${k}: ${val}`)
                        .join("\n")}
                    </pre>
                    <div className="row wrap">
                      {["GET", "HEAD", "OPTIONS"].includes(v.method) && (
                        <button type="button" className="btn small" onClick={() => void replay(v.id)}>
                          {t("Send again")}
                        </button>
                      )}
                      {typeof reply === "string" && <span className="small muted">{reply}</span>}
                      {reply && typeof reply !== "string" && (
                        <span className={`small ${reply.error ? "error" : statusClass(reply.status)}`}>
                          {reply.error ?? t("The site answered {status}.", { status: reply.status })}
                        </span>
                      )}
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
