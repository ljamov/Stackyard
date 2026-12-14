import { useState } from "react";
import { checkForUpdate, installUpdate, progressText, rollBackUpdate, setBetaUpdates, useUpdate } from "../lib/updates";
import { useModules } from "../lib/modules";
import { ReleaseNotes } from "./ReleaseNotes";
import { useT } from "../lib/i18n";

/** Stackyard's version, and installing a newer one when there is one. */
export function Updates() {
  const t = useT();
  const { status, progress, error } = useUpdate();
  const { isOn } = useModules();
  const [confirmBack, setConfirmBack] = useState(false);
  if (!status) return null;

  const { available } = status;
  return (
    <section aria-labelledby="upd-h" className="card stack">
      <div className="row wrap between centered">
        <div>
          <h2 id="upd-h">Stackyard {status.current}</h2>
          <p className="muted small">
            {!status.configured
              ? t("This build can't check for updates.")
              : available?.pro
                ? t("Stackyard Pro is ready to install")
                : available
                  ? t("Version {version} is available.", { version: available.version })
                : status.checked_at
                  ? t("Up to date, checked {time}.", { time: new Date(status.checked_at).toLocaleString() })
                  : isOn("updates")
                    ? t(
                        "Checks for updates every half hour and when you open the window, and tells you when one is out. Nothing installs until you say so.",
                      )
                    : t("Automatic checks are off (Updates, under Features).")}
          </p>
        </div>
        {status.configured && !available && (
          <button type="button" className="btn small" onClick={checkForUpdate} disabled={status.checking}>
            {status.checking ? t("Checking…") : t("Check for updates")}
          </button>
        )}
      </div>

      {available && (
        <div className="stack tight">
          {available.notes && (
            <>
              <h3 className="small">{t("What's new in {version}", { version: available.version })}</h3>
              <ReleaseNotes text={available.notes} />
            </>
          )}
          <div className="row wrap">
            <button type="button" className="btn primary" onClick={installUpdate} disabled={status.installing}>
              {status.installing
                ? t("Installing…")
                : available.pro
                  ? t("Install Stackyard Pro and restart")
                  : t("Install {version} and restart", { version: available.version })}
            </button>
            <span className="muted small">
              {status.installing
                ? progressText(progress)
                : t("Running services stop for a moment and start again in the new version.")}
            </span>
          </div>
        </div>
      )}

      {status.configured && (
        <div className="stack tight">
          <label className="row small">
            <input
              type="checkbox"
              checked={status.beta}
              disabled={status.checking || status.installing}
              onChange={(e) => void setBetaUpdates(e.target.checked)}
            />
            {t("Get beta versions")}
          </label>
          <p className="muted small">
            {status.beta
              ? t("You get new versions before they are marked stable, and every stable one too. Untick to wait for stable versions; nothing is taken away.")
              : t("Beta versions come out first, so they may have more bugs.")}
          </p>
          {status.previous && (
            <div className="row wrap centered">
              {confirmBack ? (
                <>
                  <span className="small">
                    {t("Go back to {version}? Running services stop for a moment, and Stackyard restarts.", {
                      version: status.previous,
                    })}
                  </span>
                  <button type="button" className="btn small" onClick={() => setConfirmBack(false)}>
                    {t("Cancel")}
                  </button>
                  <button
                    type="button"
                    className="btn small danger"
                    disabled={status.installing}
                    onClick={() => {
                      setConfirmBack(false);
                      void rollBackUpdate();
                    }}
                  >
                    {t("Roll back to {version}", { version: status.previous })}
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  className="btn small ghost"
                  disabled={status.installing}
                  title={t("Installs the version that ran before the last update, signed with the same key")}
                  onClick={() => setConfirmBack(true)}
                >
                  {t("Roll back to {version}", { version: status.previous })}
                </button>
              )}
            </div>
          )}
        </div>
      )}

      {status.whats_new && (
        <details>
          <summary className="small">{t("What's new in {version}", { version: status.current })}</summary>
          <ReleaseNotes text={status.whats_new} />
        </details>
      )}

      {(error ?? status.problem) && (
        <p className="error small" role="alert">
          {error ?? status.problem}
        </p>
      )}
    </section>
  );
}
