import { useCallback, useEffect, useState, type FormEvent } from "react";
import { api, errorText, type Webhook, type WebhookStatus } from "../lib/api";
import { useT } from "../lib/i18n";
import { useBusy } from "../lib/tabLife";

function when(at: number) {
  return new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

/** JSON bodies laid out on lines; anything else as it came. */
function pretty(body: string) {
  try {
    return JSON.stringify(JSON.parse(body), null, 2);
  } catch {
    return body;
  }
}

function statusClass(status: number) {
  return status >= 200 && status < 400 ? "strong" : "warn";
}

/**
 * The webhook inspector: a catcher on this computer for webhooks from
 * payment providers and Git hosts. Each request is kept, can be passed on
 * to a site, and sent again.
 */
export function Webhooks() {
  const t = useT();
  const [status, setStatus] = useState<WebhookStatus | null>(null);
  const [forward, setForward] = useState("");
  const [picked, setPicked] = useState<Webhook | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const take = useCallback((s: WebhookStatus) => {
    setStatus(s);
    setForward((f) => (f === "" ? s.forward : f));
  }, []);
  const reload = useCallback(() => {
    api
      .webhookStatus()
      .then(take)
      .catch((e) => setError(errorText(e)));
  }, [take]);
  useEffect(reload, [reload]);
  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    api.onWebhooksChanged(reload).then((u) => (cancelled ? u() : (off = u)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, [reload]);

  async function act(label: string, work: () => Promise<WebhookStatus | void>) {
    setBusy(label);
    setError(null);
    try {
      const s = await work();
      if (s) take(s);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  async function open(id: number) {
    try {
      setPicked(await api.webhookRequest(id));
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function replay(id: number) {
    await act("Sending again…", async () => {
      const reply = await api.webhookReplay(id);
      const s = await api.webhookStatus();
      take(s);
      setPicked((p) => (p && p.id === id ? { ...p, reply } : p));
    });
  }

  function saveForward(e: FormEvent) {
    e.preventDefault();
    void act("Saving…", () => api.webhookSetForward(forward));
  }

  const address = status?.public_url ?? status?.url;

  return (
    <>
      <header className="page-header">
        <div>
          <h1>{t("Webhooks")}</h1>
          <p className="muted">
            Catch webhooks from payment providers, Git hosts and form services, read what they send, pass them on to a
            site and send them again. The catcher runs only while it is on.
          </p>
        </div>
        <button
          type="button"
          className={status?.on ? "btn" : "btn primary"}
          disabled={busy !== null || !status}
          onClick={() => act(status?.on ? "Stopping…" : "Starting…", () => api.webhookSwitch(!status?.on))}
        >
          {status?.on ? "Stop catcher" : "Start catcher"}
        </button>
      </header>

      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}

      <section className="card stack" aria-labelledby="hook-address">
        <h2 id="hook-address">Address</h2>
        {status?.on && address ? (
          <div className="list-row">
            <span className="mono small">{address}/…</span>
            <button
              type="button"
              className="btn small"
              onClick={() =>
                navigator.clipboard
                  .writeText(address)
                  .then(() => {
                    setCopied(true);
                    setTimeout(() => setCopied(false), 2000);
                  })
                  .catch(() => setError("Could not copy; select the address and copy it by hand."))
              }
            >
              {copied ? "Copied" : "Copy"}
            </button>
          </div>
        ) : (
          <p className="muted small">Start the catcher to get an address.</p>
        )}
        {status?.on && (
          <div className="row wrap">
            <button
              type="button"
              className="btn small"
              disabled={busy !== null}
              onClick={() =>
                act(status.public_url ? "Closing…" : "Asking Cloudflare for an address…", () =>
                  api.webhookPublic(!status.public_url),
                )
              }
            >
              {status.public_url ? "Remove public address" : "Get a public address"}
            </button>
            <span className="muted small">
              {status.public_url
                ? "Senders on the internet can reach the catcher at this address until you remove it."
                : "For senders on the internet (Stripe, GitHub); uses a free Cloudflare quick tunnel."}
            </span>
          </div>
        )}
        <form className="row wrap" onSubmit={saveForward}>
          <label className="small" htmlFor="hook-forward">
            Pass on to
          </label>
          <input
            id="hook-forward"
            className="mono"
            placeholder="https://shop.stack"
            value={forward}
            onChange={(e) => setForward(e.target.value)}
          />
          <button type="submit" className="btn small" disabled={busy !== null || forward.trim() === (status?.forward ?? "")}>
            Save
          </button>
        </form>
        <p className="muted small">
          With an address here, each request goes on to it with the same path (…/stripe/webhook →{" "}
          <span className="mono">{(forward.trim() || "https://shop.stack").replace(/\/+$/, "")}/stripe/webhook</span>),
          and the site's answer goes back to the sender. Without one, the catcher answers 200 OK.
        </p>
        {busy && <p className="muted small">{busy}</p>}
      </section>

      <section className="card stack" aria-labelledby="hook-list">
        <div className="row between centered">
          <h2 id="hook-list">Requests ({status?.requests.length ?? 0})</h2>
          {(status?.requests.length ?? 0) > 0 && (
            <button
              type="button"
              className="btn small ghost"
              onClick={() => {
                setPicked(null);
                void act("Clearing…", () => api.webhookClear());
              }}
            >
              Clear
            </button>
          )}
        </div>
        {status?.requests.length === 0 && <p className="muted small">Nothing has come in yet. The last 100 are kept.</p>}
        {status?.requests.map((h) => (
          <div key={h.id} className="list-row" aria-current={picked?.id === h.id ? "true" : undefined}>
            <button type="button" className="link small" onClick={() => open(h.id)}>
              <span className="mono">
                {h.method} {h.path}
              </span>
            </button>
            <span className="row small">
              {h.reply && (
                <span className={statusClass(h.reply.status)}>{h.reply.error ? "not passed on" : h.reply.status}</span>
              )}
              <span className="muted">{when(h.at)}</span>
            </span>
          </div>
        ))}
      </section>

      {picked && (
        <section className="card stack" aria-labelledby="hook-picked">
          <div className="row between centered wrap">
            <h2 id="hook-picked" className="mono">
              #{picked.id} {picked.method} {picked.path}
            </h2>
            <span className="row">
              <button
                type="button"
                className="btn small"
                disabled={busy !== null || !status?.forward || picked.size > picked.body.length}
                title={status?.forward ? `Send it to ${status.forward}${picked.path}` : "Set an address to pass on to first"}
                onClick={() => replay(picked.id)}
              >
                Send again
              </button>
              <button type="button" className="btn small ghost" onClick={() => setPicked(null)}>
                Close
              </button>
            </span>
          </div>
          <details open>
            <summary className="small">Headers ({picked.headers.length})</summary>
            <table className="small mono">
              <tbody>
                {picked.headers.map(([k, v], i) => (
                  <tr key={i}>
                    <td className="muted">{k}</td>
                    <td style={{ wordBreak: "break-all" }}>{v}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </details>
          <div className="stack">
            <span className="small strong">
              Body ({picked.size.toLocaleString()} bytes{picked.size > picked.body.length ? ", cut to 256 KB" : ""})
            </span>
            <pre className="log mono small">{pretty(picked.body) || "(empty)"}</pre>
          </div>
          {picked.reply && (
            <div className="stack">
              <span className="small strong">
                Answer from the site:{" "}
                {picked.reply.error ? (
                  <span className="warn">{picked.reply.error}</span>
                ) : (
                  <span className={statusClass(picked.reply.status)}>{picked.reply.status}</span>
                )}
              </span>
              {picked.reply.body && <pre className="log mono small">{pretty(picked.reply.body)}</pre>}
            </div>
          )}
        </section>
      )}
    </>
  );
}
