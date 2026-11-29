import { useCallback, useEffect, useState } from "react";
import { api, errorText, type RemoteBackup, type TransferOutcome } from "../lib/api";
import { useBusy } from "../lib/tabLife";

const listeners = new Set<() => void>();
/** Tells open history lists that an upload or undo happened. */
export function historyChanged() {
  listeners.forEach((l) => l());
}

function plural(n: number, one: string, many = `${one}s`) {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}

function summary(b: RemoteBackup) {
  const parts = [
    b.replaced.length > 0 && `${plural(b.replaced.length, "file")} replaced`,
    b.added.length > 0 && `${plural(b.added.length, "file")} added`,
    b.deleted.length > 0 && `${plural(b.deleted.length, "file")} deleted`,
  ].filter(Boolean);
  return parts.join(", ");
}

/** Undoes one upload: the old server copies go back, added files are deleted. */
export function UndoButton({
  connectionId,
  backup,
  label = "Undo this upload",
  disabled,
  onDone,
}: {
  connectionId: string;
  backup: string;
  label?: string;
  disabled?: boolean;
  onDone?: (outcome: TransferOutcome) => void;
}) {
  const [state, setState] = useState<"idle" | "ask" | "busy">("idle");
  const [result, setResult] = useState<string | null>(null);
  useBusy(state === "busy");
  async function undo() {
    setState("busy");
    try {
      const outcome = await api.remoteUndo(connectionId, backup);
      setResult(
        outcome.failed.length
          ? `Put back ${plural(outcome.done, "file")}; ${plural(outcome.failed.length, "file")} failed: ${outcome.failed[0].error}. Try Undo again.`
          : `Undone: ${plural(outcome.done, "file")} put back as they were.`,
      );
      historyChanged();
      onDone?.(outcome);
    } catch (e) {
      setResult(errorText(e));
    } finally {
      setState("idle");
    }
  }
  if (result) return <span className={result.startsWith("Undone") ? "ok small" : "error small"}>{result}</span>;
  if (state === "ask")
    return (
      <span className="row wrap centered">
        <button type="button" className="btn small danger" onClick={undo}>
          Put the server back?
        </button>
        <button type="button" className="link small" onClick={() => setState("idle")}>
          Cancel
        </button>
      </span>
    );
  return (
    <button type="button" className="btn small" disabled={disabled || state === "busy"} onClick={() => setState("ask")}>
      {state === "busy" ? "Undoing…" : label}
    </button>
  );
}

/** A server's recent uploads, each with Undo. */
export function UploadHistory({ connectionId, disabled }: { connectionId: string; disabled: boolean }) {
  const [list, setList] = useState<RemoteBackup[]>([]);
  const reload = useCallback(() => {
    api
      .remoteBackups(connectionId)
      .then(setList)
      .catch(() => setList([]));
  }, [connectionId]);
  useEffect(() => {
    reload();
    listeners.add(reload);
    return () => {
      listeners.delete(reload);
    };
  }, [reload]);
  if (list.length === 0) return null;
  return (
    <details className="upload-history">
      <summary className="small">Recent uploads you can undo ({list.length})</summary>
      <p className="muted small">
        Before an upload replaces or deletes files on the server, their old copies are kept on this computer (the last 10
        uploads; files over 100 MB are not kept).
      </p>
      {list.map((b, i) => (
        <div key={b.id} className="row between wrap centered history-row">
          <span className="small">
            <strong>{new Date(b.at * 1000).toLocaleString()}</strong> · {summary(b)}
            {b.not_kept.length > 0 && <span className="warn"> · {plural(b.not_kept.length, "big file")} not kept</span>}
            {i > 0 && <span className="muted"> · undo newer uploads first</span>}
          </span>
          <span className="row centered">
            <UndoButton connectionId={connectionId} backup={b.id} label="Undo" disabled={disabled} />
            <button
              type="button"
              className="link small"
              onClick={() =>
                api
                  .remoteForgetBackup(connectionId, b.id)
                  .then(setList)
                  .catch((e) => console.error(errorText(e)))
              }
            >
              Forget
            </button>
          </span>
        </div>
      ))}
    </details>
  );
}
