import { useEffect, useMemo, useState } from "react";
import { api, errorText, type FileCompare } from "../lib/api";
import { diffLines, lines, type DiffLine } from "../lib/diff";

/** Lines of context kept around each change; longer same stretches fold. */
const CONTEXT = 3;

type Piece = { kind: "lines"; lines: DiffLine[] } | { kind: "fold"; lines: DiffLine[] };

function fold(diff: DiffLine[]): Piece[] {
  const out: Piece[] = [];
  let i = 0;
  while (i < diff.length) {
    if (diff[i].kind !== "same") {
      let j = i;
      while (j < diff.length && diff[j].kind !== "same") j++;
      out.push({ kind: "lines", lines: diff.slice(i, j) });
      i = j;
      continue;
    }
    let j = i;
    while (j < diff.length && diff[j].kind === "same") j++;
    const run = diff.slice(i, j);
    const keepBefore = i === 0 ? 0 : CONTEXT;
    const keepAfter = j === diff.length ? 0 : CONTEXT;
    if (run.length > keepBefore + keepAfter + 2) {
      if (keepBefore) out.push({ kind: "lines", lines: run.slice(0, keepBefore) });
      out.push({ kind: "fold", lines: run.slice(keepBefore, run.length - keepAfter) });
      if (keepAfter) out.push({ kind: "lines", lines: run.slice(run.length - keepAfter) });
    } else out.push({ kind: "lines", lines: run });
    i = j;
  }
  return out;
}

/**
 * A file as it is on the server (left, -) and in the site folder (right, +),
 * line by line, with unchanged stretches folded.
 */
export function FileDiff({ connectionId, path, onClose }: { connectionId: string; path: string; onClose: () => void }) {
  const [data, setData] = useState<FileCompare | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [opened, setOpened] = useState<Set<number>>(new Set());
  useEffect(() => {
    setData(null);
    setError(null);
    api
      .remoteCompareFile(connectionId, path)
      .then(setData)
      .catch((e) => setError(errorText(e)));
  }, [connectionId, path]);

  const diff = useMemo(
    () => (data && !data.binary && !data.too_big ? diffLines(lines(data.server ?? ""), lines(data.local ?? "")) : null),
    [data],
  );
  const pieces = useMemo(() => (diff ? fold(diff) : []), [diff]);
  const added = diff?.filter((l) => l.kind === "add").length ?? 0;
  const removed = diff?.filter((l) => l.kind === "remove").length ?? 0;

  return (
    <section className="card stack tight file-diff" aria-label={`What changed in ${path}`}>
      <div className="row between wrap centered">
        <div className="stack tight">
          <h4 className="small mono">{path}</h4>
          {diff && (
            <span className="small">
              <span className="diff-add-text">+{added}</span> <span className="diff-remove-text">−{removed}</span>{" "}
              <span className="muted">— lines marked + are only in the site folder, − only on the server</span>
            </span>
          )}
        </div>
        <button type="button" className="btn small ghost" onClick={onClose}>
          Close
        </button>
      </div>
      {!data && !error && <p className="muted small">Reading the file on both sides…</p>}
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {data?.binary && <p className="muted small">This isn't a text file, so it can't be compared line by line.</p>}
      {data?.too_big && <p className="muted small">This file is over 2 MB, so it isn't compared line by line.</p>}
      {data && !data.binary && !data.too_big && data.local === null && <p className="muted small">Only on the server.</p>}
      {data && !data.binary && !data.too_big && data.server === null && <p className="muted small">Only in the site folder.</p>}
      {diff && diff.length > 0 && added + removed === 0 && <p className="ok small">The text is the same on both sides; only the date differs.</p>}
      {diff && added + removed > 0 && (
        <div className="diff-body" role="table">
          {pieces.map((piece, i) =>
            piece.kind === "fold" && !opened.has(i) ? (
              <button key={i} type="button" className="diff-fold" onClick={() => setOpened(new Set(opened).add(i))}>
                Show {piece.lines.length} unchanged lines
              </button>
            ) : (
              piece.lines.map((l, j) => (
                <div key={`${i}-${j}`} role="row" className={`diff-line diff-${l.kind}`}>
                  <span className="diff-no" role="cell">
                    {l.a ?? ""}
                  </span>
                  <span className="diff-no" role="cell">
                    {l.b ?? ""}
                  </span>
                  <span className="diff-mark" role="cell">
                    {l.kind === "add" ? "+" : l.kind === "remove" ? "−" : " "}
                  </span>
                  <span className="diff-text" role="cell">
                    {l.text || " "}
                  </span>
                </div>
              ))
            ),
          )}
        </div>
      )}
    </section>
  );
}
