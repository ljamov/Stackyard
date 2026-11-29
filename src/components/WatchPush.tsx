import { useEffect, useRef, useState } from "react";
import { api, errorText, type PlannedFile } from "../lib/api";
import { looksSecret } from "../lib/secrets";
import { historyChanged, UndoButton } from "./UploadUndo";

/** How often the site folder is looked at while watching. */
const EVERY_MS = 3000;
/** Failed pushes in a row before watching turns itself off. */
const GIVE_UP_AFTER = 3;

type Push = { at: number; files: string[]; failed: number; backup?: string; error?: string };

function plural(n: number, one: string) {
  return `${n} ${n === 1 ? one : `${one}s`}`;
}

/**
 * "Push on save": while on, files saved in the site folder are uploaded to
 * this server a few seconds later. Ignored files never go, files that look
 * like secrets are held back, and nothing is ever deleted on the server.
 */
export function WatchPush({
  connectionId,
  serverName,
  disabled,
  onBusy,
}: {
  connectionId: string;
  serverName: string;
  /** Another transfer is running; watching waits for it. */
  disabled: boolean;
  onBusy: (busy: boolean) => void;
}) {
  const [on, setOn] = useState(false);
  const [pushes, setPushes] = useState<Push[]>([]);
  const [held, setHeld] = useState<string[]>([]);
  const [gone, setGone] = useState(0);
  const [stoppedWhy, setStoppedWhy] = useState<string | null>(null);
  const [pushing, setPushing] = useState(false);
  const disabledRef = useRef(disabled);
  disabledRef.current = disabled;
  const onBusyRef = useRef(onBusy);
  onBusyRef.current = onBusy;

  useEffect(() => {
    if (!on) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    // Saved files not pushed yet, kept across looks so a failed push tries again.
    const waiting = new Map<string, PlannedFile>();
    let failures = 0;

    async function look() {
      if (!alive) return;
      if (!disabledRef.current) {
        try {
          const check = await api.remoteWatchCheck(connectionId);
          if (!alive) return;
          const secret: string[] = [];
          for (const f of check.saved) {
            if (looksSecret(f.path)) secret.push(f.path);
            else waiting.set(f.path, f);
          }
          if (secret.length) setHeld((h) => [...new Set([...secret, ...h])].slice(0, 50));
          if (check.gone.length) setGone((n) => n + check.gone.length);
          if (waiting.size) {
            const files = [...waiting.values()];
            setPushing(true);
            onBusyRef.current(true);
            try {
              const outcome = await api.remoteRun(connectionId, files);
              const failed = new Set(outcome.failed.map((f) => f.path));
              for (const f of files) if (!failed.has(f.path)) waiting.delete(f.path);
              failures = failed.size ? failures + 1 : 0;
              setPushes((p) =>
                [{ at: Date.now(), files: files.map((f) => f.path), failed: failed.size, backup: outcome.backup ?? undefined }, ...p].slice(0, 5),
              );
              if (outcome.backup) historyChanged();
            } catch (e) {
              failures++;
              setPushes((p) => [{ at: Date.now(), files: files.map((f) => f.path), failed: files.length, error: errorText(e) }, ...p].slice(0, 5));
            } finally {
              setPushing(false);
              onBusyRef.current(false);
            }
            if (failures >= GIVE_UP_AFTER) {
              setStoppedWhy(`Stopped after ${GIVE_UP_AFTER} pushes in a row failed. Check the connection, then turn it on again.`);
              setOn(false);
              return;
            }
          }
        } catch (e) {
          if (!alive) return;
          setStoppedWhy(errorText(e));
          setOn(false);
          return;
        }
      }
      if (alive) timer = setTimeout(look, EVERY_MS);
    }
    look();
    return () => {
      alive = false;
      if (timer) clearTimeout(timer);
      api.remoteWatchStop(connectionId).catch(() => {});
    };
  }, [on, connectionId]);

  return (
    <div className="stack tight watch-push">
      <div className="row wrap centered">
        <label className="check small" title="Uploads each file you save in the site folder a few seconds later. Files in the ignore list never go, and nothing is deleted on the server.">
          <input
            type="checkbox"
            checked={on}
            onChange={(e) => {
              setStoppedWhy(null);
              if (e.target.checked) {
                setHeld([]);
                setGone(0);
              }
              setOn(e.target.checked);
            }}
          />
          Push on save
        </label>
        {on && (
          <span className="muted small" role="status">
            {pushing
              ? "Uploading what you saved…"
              : disabled
                ? "Waiting for the other transfer to finish…"
                : `Watching the site folder; saved files go to ${serverName} within a few seconds.`}
          </span>
        )}
      </div>
      {stoppedWhy && (
        <p className="error small" role="alert">
          Push on save stopped: {stoppedWhy}
        </p>
      )}
      {on && held.length > 0 && (
        <p className="warn small">
          Held back because {held.length === 1 ? "it looks" : "they look"} like passwords or keys:{" "}
          <span className="mono">{held.slice(0, 5).join(", ")}</span>
          {held.length > 5 && ` and ${held.length - 5} more`}. Upload {held.length === 1 ? "it" : "them"} with Upload changes if
          the server needs {held.length === 1 ? "it" : "them"}.
        </p>
      )}
      {on && gone > 0 && (
        <p className="muted small">
          {plural(gone, "file")} deleted in the site folder {gone === 1 ? "stays" : "stay"} on the server; Upload changes with
          “Also delete” removes them there.
        </p>
      )}
      {pushes.length > 0 && (
        <ul className="plain-list stack tight" aria-label="Pushed on save">
          {pushes.map((p) => (
            <li key={p.at} className="row wrap centered small">
              <span className="muted">{new Date(p.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" })}</span>
              <span className="mono">{p.files.length === 1 ? p.files[0] : plural(p.files.length, "file")}</span>
              {p.error ? (
                <span className="error">{p.error}</span>
              ) : p.failed ? (
                <span className="warn">{plural(p.failed, "file")} failed, trying again</span>
              ) : (
                <span className="ok">uploaded</span>
              )}
              {p.backup && <UndoButton connectionId={connectionId} backup={p.backup} label="Undo" />}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
