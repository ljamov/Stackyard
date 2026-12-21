import { useState } from "react";
import { api, errorText, type DataFolder as Folder } from "../lib/api";
import { useLoad } from "../lib/useLoad";
import { useT } from "../lib/i18n";
import { useBusy } from "../lib/tabLife";

/** Where Stackyard keeps its data, with a way to move all of it to another
 * folder or drive. The move itself happens while Stackyard restarts. */
export function DataFolder() {
  const t = useT();
  const folder = useLoad<Folder | null>(api.dataFolder, null).data;
  const [to, setTo] = useState("");
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useBusy(busy);
  if (!folder) return null;

  async function pick() {
    const picked = await api.pickFolder(t("Move Stackyard's data to"), to || undefined);
    if (picked) {
      setTo(picked);
      setConfirming(false);
    }
  }

  async function move() {
    if (!confirming) {
      setConfirming(true);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.moveDataFolder(to);
      // Stackyard restarts now.
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
      setConfirming(false);
    }
  }

  return (
    <section aria-labelledby="data-h" className="card stack">
      <h2 id="data-h">{t("Data folder")}</h2>
      <p className="muted">
        {t("Stackyard keeps its runtimes, services, databases, settings and logs here. Your site folders stay where they are.")}
      </p>
      <p className="mono small">{folder.path}</p>
      {folder.move_error && <p className="error small">{folder.move_error}</p>}
      {folder.can_move ? (
        <>
          <div className="row wrap">
            <input
              className="mono"
              style={{ flex: 1, minWidth: 220 }}
              value={to}
              placeholder={t("New folder, for example D:\\Stackyard")}
              aria-label={t("New data folder")}
              onChange={(e) => {
                setTo(e.target.value);
                setConfirming(false);
              }}
            />
            <button type="button" className="btn" onClick={() => void pick()}>
              {t("Browse…")}
            </button>
            <button type="button" className="btn primary" disabled={!to.trim() || busy} onClick={() => void move()}>
              {busy ? t("Restarting…") : confirming ? t("Restart and move") : t("Move data")}
            </button>
          </div>
          {confirming && (
            <p className="muted">
              {t("Stackyard stops its services, restarts and moves everything to {folder}. This can take a few minutes on a slow drive. The folder must be empty or new.", { folder: to })}
            </p>
          )}
        </>
      ) : (
        <p className="muted">{t("STACKYARD_HOME sets this folder, so it can't be moved from here.")}</p>
      )}
      {error && <p className="error small">{error}</p>}
    </section>
  );
}
