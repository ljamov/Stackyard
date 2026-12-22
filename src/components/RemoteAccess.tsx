import { useEffect, useState } from "react";
import { api, errorText, type RemoteCode, type RemoteStatus, type RemoteTokens } from "../lib/api";
import { useT } from "../lib/i18n";
import { useProActive } from "../lib/licence";

function when(iso: string | null): string {
  return iso ? new Date(iso).toLocaleString() : "never";
}

/**
 * Settings › Phone and AI apps (Pro): reach this PC from a phone, or from an
 * AI app such as Claude or ChatGPT on the phone, through Stackyard Cloud.
 */
export function RemoteAccess() {
  const t = useT();
  const pro = useProActive("remote");
  const [status, setStatus] = useState<RemoteStatus | null>(null);
  const [tokens, setTokens] = useState<RemoteTokens | null>(null);
  const [code, setCode] = useState<RemoteCode | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!pro) return;
    let live = true;
    const load = () =>
      api
        .remoteStatus()
        .then((s) => live && setStatus(s))
        .catch(() => {});
    void load();
    const timer = setInterval(load, 5000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [pro]);

  useEffect(() => {
    if (!status?.on) return;
    api
      .remoteTokens()
      .then(setTokens)
      .catch((e) => setError(errorText(e)));
  }, [status?.on, code]);

  if (!pro || !status?.allowed) return null;

  async function run<T>(work: () => Promise<T>, then: (v: T) => void) {
    setBusy(true);
    setError(null);
    try {
      then(await work());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section aria-labelledby="remote-h" className="card stack">
      <h2 id="remote-h">{t("Phone and AI apps")}</h2>
      <p className="muted">
        {t(
          "See and control this PC from your phone, and let AI apps on the phone (Claude, ChatGPT) use Stackyard, while you're away. It goes through Stackyard Cloud: nothing on this PC is opened to the internet, and your sites' files stay here. It works while this PC is on and Stackyard runs.",
        )}
      </p>
      <label className="row">
        <input
          type="checkbox"
          checked={status.on}
          disabled={busy}
          onChange={(e) => void run(() => api.remoteSet(e.target.checked), setStatus)}
        />
        <span>{t("Remote access")}</span>
        {status.on && (
          <span className={`small ${status.connected ? "ok" : "muted"}`}>
            {status.connected ? t("Connected") : status.error ? status.error : t("Connecting…")}
          </span>
        )}
      </label>

      {status.on && (
        <>
          <div className="row wrap">
            <button type="button" className="btn" disabled={busy} onClick={() => void run(() => api.remoteCode("phone"), setCode)}>
              {t("Add a phone")}
            </button>
            <button type="button" className="btn" disabled={busy} onClick={() => void run(() => api.remoteCode("ai"), setCode)}>
              {t("Connect an AI app")}
            </button>
          </div>

          {code?.kind === "phone" && (
            <div className="row wrap phone-link">
              {code.qr && <span className="phone-qr" role="img" aria-label={t("QR code to sign in on the phone")} dangerouslySetInnerHTML={{ __html: code.qr }} />}
              <span className="stack tight">
                <span>{t("Scan it with the phone's camera. Then choose Add to Home Screen in the browser's menu, so Stackyard opens like an app.")}</span>
                <span className="muted small">
                  {t("Or open {url} on the phone and type", { url: code.phone_url.split("#")[0] })} <strong className="mono">{code.code}</strong>.{" "}
                  {t("The code works once, for 10 minutes.")}
                </span>
              </span>
            </div>
          )}

          {code?.kind === "ai" && (
            <ol className="stack tight remote-steps">
              <li>
                {t("In the AI app, add a custom connector (Claude: Settings › Connectors; ChatGPT: Settings › Apps and connectors) with this address:")}{" "}
                <span className="mono">{code.mcp_url}</span>{" "}
                <button type="button" className="btn small ghost" onClick={() => void navigator.clipboard?.writeText(code.mcp_url)}>
                  {t("Copy")}
                </button>
              </li>
              <li>
                {t("When it asks you to sign in, type this code:")} <strong className="mono">{code.code}</strong>{" "}
                <span className="muted small">{t("(works once, for 10 minutes)")}</span>
              </li>
              <li className="muted small">
                {t("The app can then use the tools you allow for AI tools in Settings. Risky actions still show an approval card here, which you can also answer from the phone page.")}
              </li>
            </ol>
          )}

          {tokens && tokens.tokens.length > 0 && (
            <ul className="remote-list">
              {tokens.tokens.map((tok) => (
                <li key={tok.id}>
                  <span className="grow">
                    <strong>{tok.name ?? (tok.kind === "phone" ? t("Phone") : t("AI app"))}</strong>{" "}
                    <span className="muted small">
                      {tok.kind === "phone" ? t("phone page") : t("AI app")} · {t("added {when}", { when: when(tok.created_at) })} ·{" "}
                      {t("last used {when}", { when: when(tok.last_used_at) })}
                    </span>
                  </span>
                  <button type="button" className="btn small ghost" disabled={busy} onClick={() => void run(() => api.remoteRevoke(tok.id), setTokens)}>
                    {t("Shut out")}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}

      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
