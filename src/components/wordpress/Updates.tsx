import { useEffect, useRef, useState } from "react";
import { errorText } from "../../lib/api";
import { useT } from "../../lib/i18n";
import { useBusy } from "../../lib/tabLife";
import { wp, type WpUpdateItem, type WpUpdateProgress, type WpUpdateResult } from "../../lib/wordpress";
import { duration } from "./SyncSteps";

type T = ReturnType<typeof useT>;

const mb = (bytes: number) => (bytes / 1e6).toFixed(1);

/** What the step at hand is doing, in words, with sizes, speed and time left while it downloads. */
function stageText(t: T, p: WpUpdateProgress, speed: number | null) {
  switch (p.stage) {
    case "download": {
      if (!p.done && !p.total) return t("Starting the download…");
      const parts = [p.total ? t("Downloading {done} of {total} MB", { done: mb(p.done), total: mb(p.total) }) : t("Downloading {done} MB", { done: mb(p.done) })];
      if (speed && speed > 0) {
        parts.push(t("{speed} MB/s", { speed: (speed / 1e6).toFixed(1) }));
        if (p.total > p.done) parts.push(t("about {time} left", { time: duration(t, Math.max(1, Math.round((p.total - p.done) / speed))) }));
      }
      return parts.join(" · ");
    }
    case "install":
      return t("Installing…");
    case "database":
      return t("Updating the database…");
    case "check":
      return t("Checking WordPress's files against wordpress.org…");
  }
}

/** How full the whole run's bar is: finished updates, plus how far the download of this one is. */
function overall(p: WpUpdateProgress) {
  const within = p.stage === "download" ? (p.total ? (p.done / p.total) * 0.6 : 0) : p.stage === "install" ? 0.7 : 0.9;
  return Math.min(100, Math.round(((p.index + within) / Math.max(1, p.count)) * 100));
}

function itemLabel(t: T, item: WpUpdateItem) {
  if (item.kind === "translations") return t("Translations");
  return item.from && item.to ? t("{name} {from} → {to}", { name: item.title || item.name, from: item.from, to: item.to }) : item.title || item.name;
}

/**
 * Runs a list of updates with a step-by-step view: which one is at hand,
 * download size, speed and time left, and what each ended as. When one
 * fails or the connection drops, Continue tries the ones not done again;
 * a download goes on from where it broke off.
 */
export function UpdatesRun({ domain, items, onFinished, onClose }: { domain: string; items: WpUpdateItem[]; onFinished?: () => void; onClose: () => void }) {
  const t = useT();
  const [queue, setQueue] = useState<WpUpdateItem[]>(items);
  const [progress, setProgress] = useState<WpUpdateProgress | null>(null);
  const [results, setResults] = useState<Map<string, WpUpdateResult>>(new Map());
  const [running, setRunning] = useState(false);
  const [stopped, setStopped] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [began, setBegan] = useState(Date.now());
  const [now, setNow] = useState(Date.now());
  const [speed, setSpeed] = useState<number | null>(null);
  const samples = useRef<{ at: number; done: number; key: string }[]>([]);
  useBusy(running);

  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    wp.onUpdateProgress((p) => {
      if (p.domain !== domain) return;
      setProgress(p);
      if (p.stage !== "download") return;
      // Speed over the last few seconds of this download.
      const key = `${p.index}:${p.name}`;
      const at = Date.now();
      const list = samples.current.filter((s) => s.key === key && at - s.at < 5000);
      list.push({ at, done: p.done, key });
      samples.current = list;
      const first = list[0];
      setSpeed(list.length > 1 && at > first.at ? ((p.done - first.done) * 1000) / (at - first.at) : null);
    }).then((f) => {
      if (gone) f();
      else off = f;
    });
    return () => {
      gone = true;
      off?.();
    };
  }, [domain]);

  useEffect(() => {
    if (!running) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [running]);

  const key = (i: WpUpdateItem) => `${i.kind}:${i.name}`;

  async function start(list: WpUpdateItem[]) {
    setQueue(list);
    setRunning(true);
    setStopped(false);
    setError(null);
    setProgress(null);
    setSpeed(null);
    setBegan(Date.now());
    setNow(Date.now());
    try {
      const run = await wp.runUpdates(domain, list);
      setResults((old) => {
        const next = new Map(old);
        for (const r of run.results) next.set(`${r.kind}:${r.name}`, r);
        return next;
      });
      setStopped(run.stopped);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setRunning(false);
      setProgress(null);
      onFinished?.();
    }
  }

  useEffect(() => {
    void start(items);
    // Started once, for the list it was opened with.
  }, []);

  const done = items.filter((i) => results.get(key(i))?.ok);
  const left = items.filter((i) => !results.get(key(i))?.ok);
  const failed = items.filter((i) => {
    const r = results.get(key(i));
    return r && !r.ok && r.error !== "stopped";
  });
  const notes = items.flatMap((i) => results.get(key(i))?.notes ?? []);
  const current = progress ? queue[progress.index] : undefined;

  return (
    <div className="stack tight wp-updates" role="status">
      {running && (
        <>
          <div className="progress" aria-hidden="true">
            <div className={progress ? "progress-fill" : "progress-fill busy"} style={{ width: progress ? `${overall(progress)}%` : "30%" }} />
          </div>
          <p className="small">
            <strong>
              {progress
                ? t("Update {n} of {count}: {item}", { n: progress.index + 1, count: progress.count, item: current ? itemLabel(t, current) : progress.title })
                : t("Starting…")}
            </strong>
          </p>
          {progress && <p className="muted small">{stageText(t, progress, speed)}</p>}
          <p className="muted small">{t("Running for {time}.", { time: duration(t, Math.max(1, Math.round((now - began) / 1000))) })}</p>
        </>
      )}
      <ul className="wp-update-list small">
        {items.map((i) => {
          const r = results.get(key(i));
          const active = running && current && key(current) === key(i);
          const mark = r?.ok ? "✓" : r && r.error !== "stopped" ? "✗" : active ? "…" : "·";
          return (
            <li key={key(i)} data-state={r?.ok ? "done" : r && r.error !== "stopped" ? "failed" : active ? "active" : "waiting"}>
              <span aria-hidden="true">{mark}</span> {itemLabel(t, i)}
              {r && !r.ok && r.error !== "stopped" && <span className="error"> · {r.error}</span>}
            </li>
          );
        })}
      </ul>
      {!running && (
        <>
          {left.length === 0 ? (
            <p className="notice small">{t("All {count} updates are done.", { count: items.length })}</p>
          ) : (
            <p className="warn small">
              {stopped && failed.length === 0
                ? t("Stopped: {done} of {count} updates are done. Continue goes on with the rest; a download goes on where it stopped.", { done: done.length, count: items.length })
                : t("{done} of {count} updates are done. Continue tries the rest again; a download goes on where it broke off.", { done: done.length, count: items.length })}
            </p>
          )}
          {notes.map((n) => (
            <p key={n} className="warn small">
              {n}
            </p>
          ))}
          {error && (
            <p className="error small" role="alert">
              {error}
            </p>
          )}
        </>
      )}
      <div className="row">
        {running ? (
          <button type="button" className="btn small" onClick={() => void wp.updatesStop()}>
            {t("Stop")}
          </button>
        ) : (
          <>
            {left.length > 0 && (
              <button type="button" className="btn small primary" onClick={() => void start(left)}>
                {t("Continue")}
              </button>
            )}
            <button type="button" className="btn small ghost" onClick={onClose}>
              {t("Close")}
            </button>
          </>
        )}
      </div>
    </div>
  );
}
