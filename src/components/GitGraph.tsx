import { useCallback, useEffect, useMemo, useState, type FormEvent } from "react";
import { api, errorText, type GitCommit, type GitHistory, type GitStatus } from "../lib/api";
import { useT } from "../lib/i18n";

const ROW = 28;
const LANE = 14;
const COLORS = ["var(--accent)", "var(--ok)", "var(--logo-2)", "var(--warn)", "var(--error)", "var(--muted)"];
const color = (lane: number) => COLORS[lane % COLORS.length];
const x = (lane: number) => LANE / 2 + lane * LANE + 2;

type Row = {
  commit: GitCommit;
  lane: number;
  /** The lane already led here from a newer commit. */
  expected: boolean;
  before: (string | null)[];
  after: (string | null)[];
};

/** Places each commit in a lane, newest first, the way `git log --graph` does. */
export function layout(commits: GitCommit[]): Row[] {
  let lanes: (string | null)[] = [];
  return commits.map((commit) => {
    let lane = lanes.indexOf(commit.hash);
    const expected = lane !== -1;
    const before = lanes.slice();
    if (!expected) {
      lane = before.indexOf(null);
      if (lane === -1) lane = before.length;
      before[lane] = commit.hash;
    }
    const after = before.map((h) => (h === commit.hash ? null : h));
    const [first, ...others] = commit.parents;
    after[lane] = first ?? null;
    for (const p of others) {
      if (after.includes(p)) continue;
      const free = after.findIndex((h, i) => h === null && i !== lane);
      if (free === -1) after.push(p);
      else after[free] = p;
    }
    while (after.length > 0 && after[after.length - 1] === null) after.pop();
    lanes = after;
    return { commit, lane, expected, before, after };
  });
}

function RowGraph({ row, width }: { row: Row; width: number }) {
  const mid = ROW / 2;
  const lines: { d: string; c: string }[] = [];
  row.before.forEach((h, i) => {
    if (h === null) return;
    if (h === row.commit.hash) {
      if (i !== row.lane || row.expected) lines.push({ d: `M${x(i)} 0 L${x(row.lane)} ${mid}`, c: color(i) });
      return;
    }
    const j = row.after.indexOf(h);
    if (j !== -1) lines.push({ d: `M${x(i)} 0 C${x(i)} ${mid} ${x(j)} ${mid} ${x(j)} ${ROW}`, c: color(j) });
  });
  row.commit.parents.forEach((p) => {
    const j = row.after.indexOf(p);
    if (j !== -1) lines.push({ d: `M${x(row.lane)} ${mid} C${x(row.lane)} ${ROW} ${x(j)} ${mid} ${x(j)} ${ROW}`, c: color(j) });
  });
  return (
    <svg width={width} height={ROW} aria-hidden="true" className="git-graph-svg">
      {lines.map((l, i) => (
        <path key={i} d={l.d} stroke={l.c} strokeWidth={2} fill="none" />
      ))}
      <circle cx={x(row.lane)} cy={mid} r={4.5} fill={color(row.lane)} stroke="var(--surface)" strokeWidth={1.5} />
    </svg>
  );
}

function ago(seconds: number) {
  const s = Math.max(0, Date.now() / 1000 - seconds);
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min`;
  if (s < 86400) return `${Math.round(s / 3600)} h`;
  if (s < 86400 * 60) return `${Math.round(s / 86400)} d`;
  return new Date(seconds * 1000).toLocaleDateString();
}

/**
 * Branches and the last commits on each, as a graph. Switching branches
 * and making a new one go through Git, which refuses when changes in the
 * folder would be lost.
 */
export function GitGraph({
  site,
  status,
  onStatus,
}: {
  site: string;
  status: GitStatus;
  onStatus: (s: GitStatus) => void;
}) {
  const t = useT();
  const [history, setHistory] = useState<GitHistory | null>(null);
  const [limit, setLimit] = useState(100);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [newName, setNewName] = useState("");

  const load = useCallback(() => {
    api
      .gitHistory(site, limit)
      .then((h) => {
        setHistory(h);
        setError(null);
      })
      .catch((e) => setError(errorText(e)));
  }, [site, limit]);
  // Reload when the branch, commits or server state change.
  useEffect(load, [load, status.branch, status.ahead, status.behind, status.changes.length]);

  const rows = useMemo(() => layout(history?.commits ?? []), [history]);
  const lanes = Math.max(1, ...rows.map((r) => Math.max(r.before.length, r.after.length, r.lane + 1)));
  const width = Math.min(lanes, 8) * LANE + 4;

  async function act(work: () => Promise<GitStatus>) {
    setBusy(true);
    try {
      onStatus(await work());
      setError(null);
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setBusy(false);
    }
  }
  async function create(e: FormEvent) {
    e.preventDefault();
    if (await act(() => api.gitCreateBranch(site, newName))) setNewName("");
  }

  if (!history) return error ? <p className="error small">{error}</p> : null;
  const local = history.branches.filter((b) => !b.remote);
  const remoteOnly = history.branches.filter((b) => b.remote && !local.some((l) => b.name.endsWith(`/${l.name}`)));

  return (
    <section className="stack git-panel" aria-label={t("Branches and history")}>
      <div className="row wrap centered">
        <label className="row small">
          {t("Branch")}
          <select
            value={status.branch ?? ""}
            disabled={busy}
            onChange={(e) => void act(() => api.gitSwitch(site, e.target.value))}
          >
            {!status.branch && <option value="">{t("No branch")}</option>}
            {local.map((b) => (
              <option key={b.name} value={b.name}>
                {b.name}
              </option>
            ))}
            {remoteOnly.length > 0 && (
              <optgroup label={t("On the server")}>
                {remoteOnly.map((b) => (
                  <option key={b.name} value={b.name}>
                    {b.name}
                  </option>
                ))}
              </optgroup>
            )}
          </select>
        </label>
        <form className="row" onSubmit={create}>
          <input
            className="mono"
            aria-label={t("New branch name")}
            placeholder={t("new-branch")}
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
          />
          <button type="submit" className="btn small" disabled={busy || !newName.trim()}>
            {t("New branch")}
          </button>
        </form>
      </div>
      {error && <p className="error small">{error}</p>}
      {rows.length === 0 ? (
        <p className="muted small">{t("No commits yet.")}</p>
      ) : (
        <ol className="git-graph">
          {rows.map((row) => (
            <li key={row.commit.hash} style={{ height: ROW }}>
              <RowGraph row={row} width={width} />
              <span className="git-subject">
                {row.commit.refs.map((r) => (
                  <span key={r} className={`git-ref${r.startsWith("HEAD -> ") ? " head" : r.startsWith("tag: ") ? " tag" : ""}`}>
                    {r.replace(/^HEAD -> /, "").replace(/^tag: /, "")}
                  </span>
                ))}
                {row.commit.subject}
              </span>
              <span className="muted small git-meta">
                {row.commit.author} · {ago(row.commit.time)}
              </span>
              <span className="mono muted small git-hash" title={row.commit.hash}>
                {row.commit.hash.slice(0, 7)}
              </span>
            </li>
          ))}
        </ol>
      )}
      {history.more && (
        <button type="button" className="link small" onClick={() => setLimit((n) => n + 200)}>
          {t("Show older commits")}
        </button>
      )}
    </section>
  );
}
