import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { secretsIn } from "../lib/secrets";
import { SecretWarning } from "./SecretWarning";
import {
  api,
  errorText,
  type PlannedFile,
  type RemoteConnection,
  type RemoteEntry,
  type RemoteProgress,
  type TransferDirection,
  type TransferOutcome,
} from "../lib/api";
import { useBusy } from "../lib/tabLife";
import { ignoreForSite, useUploadIgnore } from "./IgnoreList";
import { Icon } from "./Icon";
import { FileDiff } from "./FileDiff";
import { UndoButton, historyChanged } from "./UploadUndo";

function size(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
}

function plural(n: number, one: string, many = `${one}s`) {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}

function wildcard(pattern: string, name: string) {
  const re = new RegExp(`^${pattern.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*").replace(/\?/g, ".")}$`);
  return re.test(name);
}

/** The same rules as the app's ignore list: a name matches anywhere, a path with / from the top. */
export function ignored(rel: string, list: string[]) {
  return list.some((p) =>
    p.includes("/") ? rel === p || rel.startsWith(`${p}/`) : rel.split("/").some((name) => wildcard(p, name)),
  );
}

const joinRel = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);
const joinRemote = (root: string, rel: string) => (rel ? `${root.replace(/\/+$/, "")}/${rel}` : root);

/** How a name in the folder compares across the two sides. */
type State = "same" | "here" | "server" | "newer-here" | "newer-server" | "differs" | "both" | "ignored";
const STATE_TEXT: Record<State, string> = {
  same: "Same",
  here: "Only here",
  server: "Only on server",
  "newer-here": "Newer here",
  "newer-server": "Newer on server",
  differs: "Different size",
  both: "",
  ignored: "Ignored",
};

type Row = { name: string; dir: boolean; local?: RemoteEntry; server?: RemoteEntry; state: State };

function compareRows(local: RemoteEntry[], server: RemoteEntry[], dir: string, skip: string[]): Row[] {
  const names = new Map<string, Row>();
  for (const e of local) names.set(e.name, { name: e.name, dir: e.dir, local: e, state: "here" });
  for (const e of server) {
    const row = names.get(e.name);
    if (row) row.server = e;
    else names.set(e.name, { name: e.name, dir: e.dir, server: e, state: "server" });
  }
  for (const row of names.values()) {
    if (ignored(joinRel(dir, row.name), skip)) row.state = "ignored";
    else if (row.local && row.server) {
      if (row.dir) row.state = "both";
      else if (row.local.size !== row.server.size) row.state = "differs";
      else if (row.local.modified && row.server.modified && Math.abs(row.local.modified - row.server.modified) > 2)
        row.state = row.local.modified > row.server.modified ? "newer-here" : "newer-server";
      else row.state = "same";
    }
  }
  return [...names.values()].sort((a, b) => Number(b.dir) - Number(a.dir) || a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
}

/** One job in the transfer queue. */
type Job = {
  id: number;
  direction: TransferDirection | "delete";
  /** Picked files and folders, relative; folders are expanded when the job starts. */
  paths: string[];
  /** Set once known; a retry starts with these. */
  files?: PlannedFile[];
  status: "waiting" | "listing" | "running" | "done" | "failed" | "stopped";
  outcome?: TransferOutcome;
  error?: string;
  /** Index of the file being sent and how much of it, from progress events. */
  at?: { index: number; total: number; path: string; done: number; size: number };
};

const JOB_VERB: Record<Job["direction"], string> = { upload: "Upload", download: "Download", delete: "Delete on server" };

/**
 * Side-by-side: the site's folder on the left, the server's on the right,
 * moving together, each name marked with how it compares. Ticked names go
 * to a transfer queue that runs one job at a time, with progress, Stop and
 * Retry for files that failed.
 */
export function RemoteBrowser({
  connection,
  disabled,
  onBusy,
}: {
  connection: RemoteConnection;
  /** Something else is using the connection (a compare or transfer started above). */
  disabled: boolean;
  onBusy: (busy: boolean) => void;
}) {
  const { data: ignore } = useUploadIgnore(connection.site);
  const skip = useMemo(() => [...(ignore?.used ?? []), ...connection.skip], [ignore, connection.skip]);
  const [dir, setDir] = useState("");
  const [root, setRoot] = useState<string | null>(null);
  const [localRoot, setLocalRoot] = useState("");
  const [local, setLocal] = useState<RemoteEntry[] | null>(null);
  const [server, setServer] = useState<RemoteEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [hideSame, setHideSame] = useState(false);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [diffOf, setDiffOf] = useState<string | null>(null);
  // Dragging names from one side to the other, with pointer events.
  const dragFrom = useRef<{ side: "local" | "server"; names: string[]; x: number; y: number; active: boolean } | null>(null);
  const [dragOver, setDragOver] = useState<{ side: "local" | "server"; count: number } | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; row: Row } | null>(null);
  useEffect(() => {
    if (!menu) return;
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent && e.key !== "Escape") return;
      setMenu(null);
    };
    window.addEventListener("pointerdown", close);
    window.addEventListener("keydown", close);
    window.addEventListener("scroll", close, true);
    return () => {
      window.removeEventListener("pointerdown", close);
      window.removeEventListener("keydown", close);
      window.removeEventListener("scroll", close, true);
    };
  }, [menu]);
  const nextId = useRef(1);
  const runningRef = useRef(false);
  const running = jobs.some((j) => j.status === "listing" || j.status === "running");
  useBusy(running);
  useEffect(() => onBusy(running), [running, onBusy]);

  const load = useCallback(
    async (at: string) => {
      setError(null);
      try {
        const [l, s] = await Promise.all([
          api.remoteLocalList(connection.id, at),
          api.remoteBrowse(connection.id, root === null ? null : joinRemote(root, at)),
        ]);
        if (root === null) setRoot(s.root);
        setLocal(l);
        setServer(s.entries);
      } catch (e) {
        setError(errorText(e));
      }
    },
    [connection.id, root],
  );

  useEffect(() => {
    api
      .remoteLocalFolder(connection.id)
      .then(setLocalRoot)
      .catch(() => {});
  }, [connection.id]);
  useEffect(() => {
    load(dir);
    setPicked(new Set());
    setConfirmDelete(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dir, connection.id]);

  // Progress for the job that is running.
  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    api
      .onRemoteProgress((p: RemoteProgress) => {
        if (p.id !== connection.id || p.step !== "transfer") return;
        setJobs((all) => all.map((j) => (j.status === "running" ? { ...j, at: p } : j)));
      })
      .then((unsubscribe) => (cancelled ? unsubscribe() : (off = unsubscribe)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, [connection.id]);

  // Runs the queue one job at a time.
  useEffect(() => {
    if (runningRef.current || disabled) return;
    const job = jobs.find((j) => j.status === "waiting");
    if (!job) return;
    runningRef.current = true;
    const update = (change: Partial<Job>) => setJobs((all) => all.map((j) => (j.id === job.id ? { ...j, ...change } : j)));
    (async () => {
      try {
        let files = job.files;
        if (!files) {
          if (job.direction === "delete") {
            files = job.paths.map((path) => ({ path, action: "delete-remote", reason: "picked", size: 0 }));
          } else {
            update({ status: "listing" });
            files = (await api.remotePlan(connection.id, job.direction, "all", false, job.paths)).files;
          }
        }
        update({ status: "running", files });
        const outcome = await api.remoteRun(connection.id, files);
        historyChanged();
        update({ status: outcome.stopped ? "stopped" : outcome.failed.length ? "failed" : "done", outcome, at: undefined });
      } catch (e) {
        update({ status: errorText(e) === "stopped" ? "stopped" : "failed", error: errorText(e), at: undefined });
      } finally {
        runningRef.current = false;
        // A finished job shows in both panes.
        load(dir);
        setJobs((all) => [...all]);
      }
    })();
  }, [jobs, disabled, connection.id, dir, load]);

  // Uploads of files that look like secrets wait for a yes.
  const [secretAsk, setSecretAsk] = useState<{ paths: string[]; files?: PlannedFile[]; risky: string[] } | null>(null);
  function enqueue(direction: Job["direction"], paths: string[], files?: PlannedFile[], sure = false) {
    if (paths.length === 0) return;
    const risky = direction === "upload" && !sure ? secretsIn(paths) : [];
    if (risky.length) {
      setSecretAsk({ paths, files, risky });
      return;
    }
    setJobs((all) => [...all, { id: nextId.current++, direction, paths, files, status: "waiting" }]);
    setPicked(new Set());
    setConfirmDelete(false);
  }

  const rows = useMemo(
    () => (local && server ? compareRows(local, server, dir, skip) : []),
    [local, server, dir, skip],
  );
  const shown = hideSame ? rows.filter((r) => r.state !== "same") : rows;
  const pickedRows = rows.filter((r) => picked.has(r.name));
  const canUpload = pickedRows.filter((r) => r.local && r.state !== "ignored");
  const canDownload = pickedRows.filter((r) => r.server && r.state !== "ignored");
  const canDelete = pickedRows.filter((r) => r.server && !r.dir && r.state !== "ignored");
  const parts = dir ? dir.split("/") : [];
  const pickable = shown.filter((r) => r.state !== "ignored");
  const allPicked = pickable.length > 0 && pickable.every((r) => picked.has(r.name));

  function pick(name: string, on: boolean) {
    const next = new Set(picked);
    if (on) next.add(name);
    else next.delete(name);
    setPicked(next);
  }
  function pickChanged() {
    setPicked(new Set(rows.filter((r) => ["here", "newer-here", "differs"].includes(r.state)).map((r) => r.name)));
  }

  function dragStart(e: React.PointerEvent, side: "local" | "server", row: Row) {
    if (e.button !== 0 || row.state === "ignored" || running) return;
    if ((e.target as HTMLElement).closest("button, input")) return;
    const names = picked.has(row.name) ? rows.filter((r) => picked.has(r.name) && r.state !== "ignored" && (side === "local" ? r.local : r.server)).map((r) => r.name) : [row.name];
    dragFrom.current = { side, names, x: e.clientX, y: e.clientY, active: false };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function dragMove(e: React.PointerEvent) {
    const d = dragFrom.current;
    if (!d) return;
    if (!d.active && Math.hypot(e.clientX - d.x, e.clientY - d.y) < 6) return;
    d.active = true;
    const over = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-side]");
    const side = over?.dataset.side as "local" | "server" | undefined;
    setDragOver(side && side !== d.side ? { side, count: d.names.length } : null);
  }
  function dragEnd() {
    const d = dragFrom.current;
    const over = dragOver;
    dragFrom.current = null;
    setDragOver(null);
    if (!d?.active || !over || over.side === d.side) return;
    enqueue(d.side === "local" ? "upload" : "download", d.names.map((n) => joinRel(dir, n)));
  }

  async function ignoreRow(row: Row) {
    try {
      await ignoreForSite(connection.site, [joinRel(dir, row.name)]);
    } catch (e) {
      setError(errorText(e));
    }
  }

  const done = jobs.filter((j) => ["done", "failed", "stopped"].includes(j.status));

  return (
    <div className="stack tight remote-browser">
      <div className="row between wrap centered">
        <nav className="row wrap centered crumbs" aria-label="Folder">
          <button type="button" className="btn small" disabled={!dir} onClick={() => setDir(parts.slice(0, -1).join("/"))}>
            Up
          </button>
          <button type="button" className="link small mono" onClick={() => setDir("")}>
            site folder
          </button>
          {parts.map((p, i) => (
            <span key={i} className="row centered">
              <span className="muted">/</span>
              <button type="button" className="link small mono" onClick={() => setDir(parts.slice(0, i + 1).join("/"))}>
                {p}
              </button>
            </span>
          ))}
        </nav>
        <div className="row wrap centered">
          <label className="check small">
            <input type="checkbox" checked={hideSame} onChange={(e) => setHideSame(e.target.checked)} />
            Hide files that are the same
          </label>
          <button type="button" className="link small" onClick={pickChanged}>
            Tick what's newer here
          </button>
          <button type="button" className="btn small ghost" onClick={() => load(dir)}>
            Refresh
          </button>
        </div>
      </div>
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {!local || !server ? (
        !error && <p className="muted small">Opening both sides…</p>
      ) : (
        <div className="dual-pane" role="grid" aria-label="This computer and the server, side by side">
          <div className="dual-head" role="row">
            <span role="columnheader">
              <input
                type="checkbox"
                aria-label="Tick everything shown"
                checked={allPicked}
                onChange={(e) => setPicked(e.target.checked ? new Set(pickable.map((r) => r.name)) : new Set())}
              />
            </span>
            <span role="columnheader" className="pane-title" title={localRoot} data-side="local" data-over={dragOver?.side === "local" || undefined}>
              This computer <span className="muted mono small">{localRoot}</span>
            </span>
            <span role="columnheader" className="state-col" />
            <span role="columnheader" className="pane-title" title={root ?? ""} data-side="server" data-over={dragOver?.side === "server" || undefined}>
              Server <span className="muted mono small">{root}</span>
            </span>
          </div>
          {shown.length === 0 && <p className="muted small pane-empty">This folder is empty on both sides.</p>}
          {shown.map((r) => {
            const off = r.state === "ignored";
            const open = () => r.dir && setDir(joinRel(dir, r.name));
            return (
              <div
                key={r.name}
                role="row"
                className={`dual-row${off ? " is-ignored" : ""}${picked.has(r.name) ? " is-picked" : ""}`}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setMenu({ x: e.clientX, y: e.clientY, row: r });
                }}
              >
                <span role="gridcell">
                  <input
                    type="checkbox"
                    disabled={off}
                    aria-label={r.name}
                    checked={picked.has(r.name)}
                    onChange={(e) => pick(r.name, e.target.checked)}
                  />
                </span>
                <Side
                  side="local"
                  over={dragOver?.side === "local"}
                  entry={r.local}
                  dir={r.dir}
                  name={r.name}
                  onOpen={open}
                  onPointerDown={(e) => r.local && dragStart(e, "local", r)}
                  onPointerMove={dragMove}
                  onPointerUp={dragEnd}
                />
                <span role="gridcell" className={`state-col state-${r.state}`}>
                  {!r.dir && ["differs", "newer-here", "newer-server"].includes(r.state) ? (
                    <button
                      type="button"
                      disabled={running}
                      title="See what changed inside this file"
                      onClick={() => setDiffOf(joinRel(dir, r.name))}
                    >
                      {STATE_TEXT[r.state]}
                    </button>
                  ) : (
                    STATE_TEXT[r.state]
                  )}
                </span>
                <Side
                  side="server"
                  over={dragOver?.side === "server"}
                  entry={r.server}
                  dir={r.dir}
                  name={r.name}
                  onOpen={open}
                  onPointerDown={(e) => r.server && dragStart(e, "server", r)}
                  onPointerMove={dragMove}
                  onPointerUp={dragEnd}
                />
              </div>
            );
          })}
        </div>
      )}
      {dragOver && (
        <p className="small drag-hint" role="status">
          Let go to {dragOver.side === "server" ? "upload" : "download"} {plural(dragOver.count, "item")}.
        </p>
      )}
      {menu && (
        <div
          className="context-menu"
          role="menu"
          style={{ left: Math.min(menu.x, window.innerWidth - 220), top: Math.min(menu.y, window.innerHeight - 240) }}
          onPointerDown={(e) => e.stopPropagation()}
        >
          {menu.row.state !== "ignored" && menu.row.local && (
            <button type="button" role="menuitem" onClick={() => (enqueue("upload", [joinRel(dir, menu.row.name)]), setMenu(null))}>
              Upload to the server
            </button>
          )}
          {menu.row.state !== "ignored" && menu.row.server && (
            <button type="button" role="menuitem" onClick={() => (enqueue("download", [joinRel(dir, menu.row.name)]), setMenu(null))}>
              Download here
            </button>
          )}
          {!menu.row.dir && menu.row.local && menu.row.server && (
            <button type="button" role="menuitem" disabled={running} onClick={() => (setDiffOf(joinRel(dir, menu.row.name)), setMenu(null))}>
              See what changed
            </button>
          )}
          {menu.row.dir && (
            <button type="button" role="menuitem" onClick={() => (setDir(joinRel(dir, menu.row.name)), setMenu(null))}>
              Open folder
            </button>
          )}
          {menu.row.state !== "ignored" && (
            <button type="button" role="menuitem" onClick={() => (ignoreRow(menu.row), setMenu(null))}>
              Ignore (never upload or download)
            </button>
          )}
          {menu.row.state !== "ignored" && menu.row.server && !menu.row.dir && (
            <button
              type="button"
              role="menuitem"
              className="danger-text"
              onClick={() => {
                setPicked(new Set([menu.row.name]));
                setConfirmDelete(true);
                setMenu(null);
              }}
            >
              Delete on the server…
            </button>
          )}
        </div>
      )}
      {diffOf && <FileDiff connectionId={connection.id} path={diffOf} onClose={() => setDiffOf(null)} />}
      {secretAsk && (
        <SecretWarning
          files={secretAsk.risky}
          verb="upload"
          onSend={() => {
            enqueue("upload", secretAsk.paths, secretAsk.files, true);
            setSecretAsk(null);
          }}
          onUntick={() => {
            enqueue(
              "upload",
              secretAsk.paths.filter((p) => !secretAsk.risky.includes(p)),
              secretAsk.files?.filter((f) => !secretAsk.risky.includes(f.path)),
              true,
            );
            setSecretAsk(null);
          }}
          onCancel={() => setSecretAsk(null)}
        />
      )}
      <div className="row wrap centered">
        <button type="button" className="btn small primary" disabled={canUpload.length === 0} onClick={() => enqueue("upload", canUpload.map((r) => joinRel(dir, r.name)))}>
          Upload {canUpload.length > 0 ? plural(canUpload.length, "item") : ""} →
        </button>
        <button type="button" className="btn small" disabled={canDownload.length === 0} onClick={() => enqueue("download", canDownload.map((r) => joinRel(dir, r.name)))}>
          ← Download {canDownload.length > 0 ? plural(canDownload.length, "item") : ""}
        </button>
        {confirmDelete ? (
          <button type="button" className="btn small danger" onClick={() => enqueue("delete", canDelete.map((r) => joinRel(dir, r.name)))}>
            Delete {plural(canDelete.length, "file")} on the server?
          </button>
        ) : (
          <button type="button" className="btn small ghost" disabled={canDelete.length === 0} onClick={() => setConfirmDelete(true)}>
            Delete on server…
          </button>
        )}
        <span className="muted small">Folders go whole, without what the ignore list leaves out.</span>
      </div>
      {jobs.length > 0 && (
        <section className="stack tight transfer-queue" aria-label="Transfer queue">
          <div className="row between centered">
            <h4 className="small">Transfer queue</h4>
            <div className="row">
              {running && (
                <button type="button" className="btn small ghost" onClick={() => api.remoteStop(connection.id)}>
                  Stop
                </button>
              )}
              {done.length > 0 && (
                <button type="button" className="link small" onClick={() => setJobs((all) => all.filter((j) => !done.includes(j)))}>
                  Clear finished
                </button>
              )}
            </div>
          </div>
          {jobs.map((j) => (
            <QueueRow
              key={j.id}
              job={j}
              connectionId={connection.id}
              onRetry={(paths, files) => enqueue(j.direction, paths, files)}
              onRemove={() => setJobs((all) => all.filter((x) => x.id !== j.id))}
            />
          ))}
        </section>
      )}
    </div>
  );
}

function Side({
  side,
  over,
  entry,
  dir,
  name,
  onOpen,
  onPointerDown,
  onPointerMove,
  onPointerUp,
}: {
  side: "local" | "server";
  /** Something is being dragged over this side. */
  over: boolean;
  entry?: RemoteEntry;
  dir: boolean;
  name: string;
  onOpen: () => void;
  onPointerDown: (e: React.PointerEvent) => void;
  onPointerMove: (e: React.PointerEvent) => void;
  onPointerUp: () => void;
}) {
  const drop = { "data-side": side, "data-over": over || undefined };
  if (!entry) return <span role="gridcell" className="pane-cell missing" {...drop} />;
  return (
    <span
      role="gridcell"
      className="pane-cell draggable"
      title="Drag to the other side to copy it there; right-click for more"
      {...drop}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
    >
      {dir ? (
        <button type="button" className="link mono pane-name" onClick={onOpen}>
          <Icon name="folder" /> {name}/
        </button>
      ) : (
        <span className="mono pane-name" title={name}>
          {name}
        </span>
      )}
      <span className="muted small pane-size">{dir ? "" : size(entry.size)}</span>
      <span className="muted small pane-date">{entry.modified ? new Date(entry.modified * 1000).toLocaleString() : ""}</span>
    </span>
  );
}

function QueueRow({
  job,
  connectionId,
  onRetry,
  onRemove,
}: {
  connectionId: string;
  job: Job;
  /** Queues the job again: these paths, or exactly these files when known. */
  onRetry: (paths: string[], files?: PlannedFile[]) => void;
  onRemove: () => void;
}) {
  const [showFailed, setShowFailed] = useState(false);
  const total = job.files?.length ?? job.paths.length;
  const label = `${JOB_VERB[job.direction]} ${job.files ? plural(total, "file") : plural(job.paths.length, "item")}`;
  const failed = job.outcome?.failed ?? [];
  const failedFiles = (job.files ?? []).filter((f) => failed.some((x) => x.path === f.path));
  const pct =
    job.status === "done"
      ? 100
      : job.at
        ? Math.round(((job.at.index + (job.at.size ? job.at.done / job.at.size : 1)) / Math.max(1, job.at.total)) * 100)
        : 0;
  const statusText =
    job.status === "waiting"
      ? "Waiting"
      : job.status === "listing"
        ? "Listing the folders…"
        : job.status === "running"
          ? job.at
            ? `${job.at.index + 1} of ${job.at.total}: ${job.at.path}`
            : "Starting…"
          : job.status === "done"
            ? `Done: ${plural(job.outcome?.done ?? 0, "file")}${job.outcome?.bytes ? ` (${size(job.outcome.bytes)})` : ""}`
            : job.status === "stopped"
              ? `Stopped after ${plural(job.outcome?.done ?? 0, "file")}`
              : job.error
                ? job.error
                : `${plural(failed.length, "file")} failed, ${plural(job.outcome?.done ?? 0, "file")} done`;
  return (
    <div className={`queue-row status-${job.status}`}>
      <div className="row between wrap centered">
        <span className="small strong">{label}</span>
        <span className={`small queue-status ${job.status === "failed" ? "error" : job.status === "done" ? "ok" : "muted"}`}>{statusText}</span>
      </div>
      {(job.status === "running" || job.status === "listing" || job.status === "done") && (
        <div className="progress queue-progress" aria-hidden="true">
          <div className={`progress-fill${job.status === "listing" ? " busy" : ""}`} style={{ width: job.status === "listing" ? "30%" : `${pct}%` }} />
        </div>
      )}
      {(job.status === "failed" || job.status === "stopped" || job.status === "waiting") && (
        <div className="row wrap centered">
          {failedFiles.length > 0 && (
            <button type="button" className="btn small" onClick={() => onRetry(failedFiles.map((f) => f.path), failedFiles)}>
              Retry {plural(failedFiles.length, "failed file")}
            </button>
          )}
          {(job.status === "stopped" || (job.status === "failed" && !job.outcome)) && (
            <button type="button" className="btn small" onClick={() => onRetry(job.paths, job.files)}>
              Start again
            </button>
          )}
          {failed.length > 0 && (
            <button type="button" className="link small" onClick={() => setShowFailed(!showFailed)}>
              {showFailed ? "Hide errors" : "Show errors"}
            </button>
          )}
          <button type="button" className="link small" onClick={onRemove}>
            {job.status === "waiting" ? "Take off the queue" : "Remove"}
          </button>
        </div>
      )}
      {job.status === "done" && job.outcome?.backup && (
        <div className="row">
          <UndoButton connectionId={connectionId} backup={job.outcome.backup} label="Undo" />
        </div>
      )}
      {showFailed &&
        failed.slice(0, 50).map((f) => (
          <p key={f.path} className="error small">
            <span className="mono">{f.path}</span>: {f.error}
          </p>
        ))}
    </div>
  );
}
