// Settings › Stackyard Pro: add, check and remove the licence key.

import { useState } from "react";
import { errorText } from "../lib/api";
import { licenceApi, useLicence, type Licence } from "../lib/licence";
import { useT } from "../lib/i18n";
import { ProBadge } from "./ProSlot";

function day(iso: string | null): string | null {
  if (!iso) return null;
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? null : d.toLocaleDateString();
}

export function ProLicence() {
  const t = useT();
  const licence = useLicence();
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  if (!licence) return null;
  // Built from the public source: nothing to unlock, so no card at all.
  if (!licence.included) return null;

  async function run(what: string, work: () => Promise<Licence>) {
    setBusy(what);
    setError(null);
    try {
      await work();
      setKey("");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  const words: Record<Licence["state"], string> = {
    free: t("Not active. Add your licence key to unlock Pro on this computer."),
    active: t("Active on this computer."),
    expired: t("This licence has run out."),
    offline: t("Paused: Stackyard could not reach the licence server for a long time. Check your connection, then Check again."),
    refused: t("The licence server did not accept this key."),
    invalid: t("The licence file on this computer can't be used. Activate the key again."),
  };
  const hasKey = licence.state !== "free";

  return (
    <section aria-labelledby="pro-h" className="card stack" id="pro-licence">
      <h2 id="pro-h">
        {t("Stackyard Pro")} <ProBadge />
      </h2>
      <p className={licence.state === "active" ? "" : "muted"} role="status">
        {words[licence.state]}
        {licence.reason && licence.state !== "active" ? ` (${licence.reason})` : ""}
      </p>
      {hasKey && (
        <dl className="kv">
          {licence.key_hint && (
            <>
              <dt>{t("Key")}</dt>
              <dd className="mono">SY-····-····-····-{licence.key_hint}</dd>
            </>
          )}
          {licence.plan && (
            <>
              <dt>{t("Plan")}</dt>
              <dd>{licence.plan}</dd>
            </>
          )}
          <dt>{t("Runs out")}</dt>
          <dd>{day(licence.expires) ?? t("Never")}</dd>
          {licence.seats != null && (
            <>
              <dt>{t("Computers")}</dt>
              <dd>{licence.seats}</dd>
            </>
          )}
          {licence.state === "active" && day(licence.offline_until) && (
            <>
              <dt>{t("Works offline until")}</dt>
              <dd>{day(licence.offline_until)}</dd>
            </>
          )}
        </dl>
      )}
      {licence.state !== "active" && (
        <form
          className="row wrap"
          onSubmit={(e) => {
            e.preventDefault();
            if (key.trim()) void run("activate", () => licenceApi.activate(key.trim()));
          }}
        >
          <input
            className="mono"
            aria-label={t("Licence key")}
            placeholder="SY-XXXX-XXXX-XXXX-XXXX"
            value={key}
            onChange={(e) => setKey(e.target.value)}
            spellCheck={false}
            autoComplete="off"
            size={28}
          />
          <button type="submit" className="btn primary" disabled={!key.trim() || busy !== null}>
            {busy === "activate" ? t("Activating…") : t("Activate")}
          </button>
        </form>
      )}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {hasKey && (
        <div className="row wrap">
          <button type="button" className="btn" disabled={busy !== null} onClick={() => void run("check", licenceApi.refresh)}>
            {busy === "check" ? t("Checking…") : t("Check again")}
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy !== null}
            onClick={() => void run("remove", licenceApi.deactivate)}
            title={t("Frees this computer's place on the licence, so the key can be used on another computer")}
          >
            {t("Remove from this computer")}
          </button>
        </div>
      )}
    </section>
  );
}
