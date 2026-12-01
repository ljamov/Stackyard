import { useEffect, useState } from "react";
import { api, errorText, type PhoneLink, type Site } from "../lib/api";
import { useT } from "../lib/i18n";

/** Open the site on a phone on the same Wi-Fi, with a QR code to scan. */
export function PhoneCard({ site }: { site: Site }) {
  const t = useT();
  const [link, setLink] = useState<PhoneLink | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.phoneLink(site.domain).then(setLink).catch(() => setLink(null));
  }, [site.domain]);
  if (!link || site.parked) return null;
  async function set(on: boolean) {
    setBusy(true);
    try {
      setLink(await api.setPhoneLink(site.domain, on));
      setError(null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="stack phone-card" aria-label={t("On your phone")}>
      <span className="strong">{t("On your phone")}</span>
      <p className="muted small">
        {t("Opens the site on phones and tablets on the same Wi-Fi, over plain HTTP on a port of its own. Windows may ask once to let Caddy (the web server) through the firewall: allow it for private networks. Pages that link to the full address (WordPress does) may send the phone there.")}
      </p>
      {link.on ? (
        <div className="row wrap phone-link">
          {link.qr && <span className="phone-qr" role="img" aria-label={t("QR code for {url}", { url: link.url ?? "" })} dangerouslySetInnerHTML={{ __html: link.qr }} />}
          <span className="stack tight">
            {link.url ? <span className="mono">{link.url}</span> : <span className="warn small">{t("This computer isn't on a network right now.")}</span>}
            <span className="row wrap">
              {link.url && (
                <button type="button" className="btn small ghost" onClick={() => void navigator.clipboard?.writeText(link.url ?? "")}>
                  {t("Copy")}
                </button>
              )}
              <button type="button" className="btn small" disabled={busy} onClick={() => set(false)}>
                {t("Turn off")}
              </button>
            </span>
          </span>
        </div>
      ) : (
        <div className="row">
          <button type="button" className="btn" disabled={busy} onClick={() => set(true)}>
            {busy ? t("Turning on…") : t("Open on my phone")}
          </button>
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
