import { useCallback, useEffect, useRef, useState } from "react";
import { IgnoredNote, ignoreForSite } from "../IgnoreList";
import { secretsIn } from "../../lib/secrets";
import { SecretWarning } from "../SecretWarning";
import { ChangeTree, rememberUnticked, startTicked, type TreeItem } from "../ChangeTree";
import { ExternalLink } from "../ExternalLink";
import { api, errorText, type RemoteConnection } from "../../lib/api";
import { useT } from "../../lib/i18n";
import {
  wp,
  type WpEnvironment,
  type WpLiveBackup,
  type WpMergeChoice,
  type WpMergeLevel,
  type WpPulled,
  type WpPausedPush,
  type WpPushed,
  type WpSyncChanges,
  type WpSyncProgress,
  type WpWay,
} from "../../lib/wordpress";
import { stageText } from "./CloneSite";
import { changeText, MovePosts, SettingList, SwitchList, Undo, UndoWith, when } from "./Merge";
import { size } from "./WordPressTools";
import { useBusy } from "../../lib/tabLife";
import { codeProblem, ConnectBackupCopy, LiveLinkStatus } from "./LiveLink";
import { duration, SyncPreview, syncPlan, SyncSteps, type SyncPlan } from "./SyncSteps";
import { LookBeforePush } from "./LookBeforePush";
import { LiveWatch } from "./LiveWatch";

type Live = NonNullable<WpEnvironment["live"]>;

/** A request from the WordPress view's Pull and Push buttons to open the
 * live panel in Servers & Git one way; `at` tells two presses apart. */
export type LiveAsk = { way: WpWay; at: number };

/** Progress of the push, pull or live read running for this copy. */
export function useSyncProgress(domain: string) {
  const [progress, setProgress] = useState<WpSyncProgress | null>(null);
  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    wp.onSyncProgress((p) => {
      if (p.domain === domain) setProgress(p);
    }).then((f) => {
      if (gone) f();
      else off = f;
    });
    return () => {
      gone = true;
      off?.();
    };
  }, [domain]);
  return [progress, setProgress] as const;
}

export function Progress({ progress, onStop }: { progress: WpSyncProgress | null; onStop: () => void }) {
  const t = useT();
  return (
    <div className="stack" role="status">
      {progress && (
        <>
          <div className="progress" aria-hidden="true">
            <div
              className={`progress-fill${progress.total ? "" : " busy"}`}
              style={{ width: progress.total ? `${Math.round((progress.done / progress.total) * 100)}%` : "30%" }}
            />
          </div>
          <p className="muted small">
            {stageText(t, progress.stage)}: {progress.message}
            {progress.stage === "files" && progress.total > 1000 && ` ${size(progress.done)} / ${size(progress.total)}`}
          </p>
        </>
      )}
      <div className="row">
        <button type="button" className="btn small" onClick={onStop}>
          {t("Stop")}
        </button>
      </div>
    </div>
  );
}

/** The Live site part of a WordPress copy's Servers & Git tab; it waits
 * to learn which site is the main one (this, or the one it is a staging of). */
export function LiveSiteTab({
  domain,
  live,
  ask,
  onEditIgnore,
  onRelinked,
}: {
  domain: string;
  live: Live;
  ask?: LiveAsk | null;
  /** Opens the site's ignore list. */
  onEditIgnore?: () => void;
  /** The copy was unlinked from its live site, or linked to another server. */
  onRelinked?: () => void;
}) {
  const t = useT();
  const [main, setMain] = useState<string | null>(null);
  const [servers, setServers] = useState<RemoteConnection[] | null>(null);
  useEffect(() => {
    wp.stagings(domain)
      .then((envs) => setMain(envs.main))
      .catch(() => setMain(domain));
    api
      .remoteConnections(domain)
      .then((d) => setServers(d.connections))
      .catch(() => setServers(null));
  }, [domain, live.connection]);
  if (!main) return null;
  // Linked through a server that was removed since: nothing here can reach it.
  const gone = live.route !== "files" && servers !== null && !servers.some((c) => c.id === live.connection);
  if (gone) {
    return (
      <section className="stack" aria-label={t("Live site")}>
        <h3 className="small">{t("Live site")}</h3>
        <p className="muted small">
          <ExternalLink url={live.url} />
        </p>
        <ServerGone domain={domain} live={live} servers={servers ?? []} onDone={() => onRelinked?.()} />
      </section>
    );
  }
  return (
    <>
      <LivePanel key={ask?.at ?? 0} domain={domain} main={main} live={live} ask={ask ?? undefined} onEditIgnore={onEditIgnore} />
      {main === domain && <LinkAnotherHost domain={domain} live={live} onDone={() => onRelinked?.()} />}
    </>
  );
}

/** The address a plugin connection's host (its code) or another server's address gives the site, for matching. */
function hostName(url: string) {
  const m = /^(?:https?:\/\/)?([^/?#:\s]+)/i.exec(url.trim());
  return m ? m[1].toLowerCase().replace(/^www\./, "") : "";
}

/** Shown when the server a copy was linked through was removed: link it to
 * another saved server of the same site, or unlink it to put it on another host. */
function ServerGone({ domain, live, servers, onDone }: { domain: string; live: Live; servers: RemoteConnection[]; onDone: () => void }) {
  const t = useT();
  const same = servers.filter((c) => c.protocol !== "plugin" || hostName(c.host) === hostName(live.url));
  const [pick, setPick] = useState(same[0]?.id ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function relink() {
    setBusy(true);
    setError(null);
    try {
      await wp.relinkLive(domain, pick);
      onDone();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="stack">
      <p className="notice small" role="status">
        {t("The server this copy was linked to was removed, so it can't push or pull. Use another saved server for {url}, or link the copy to another host.", { url: live.url })}
      </p>
      {same.length > 0 && (
        <div className="row">
          <select aria-label={t("Server")} value={pick} onChange={(e) => setPick(e.target.value)}>
            {same.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name} · {c.host}
              </option>
            ))}
          </select>
          <button type="button" className="btn small" disabled={!pick || busy} onClick={() => void relink()}>
            {t("Use this server")}
          </button>
        </div>
      )}
      <LinkAnotherHost domain={domain} live={live} onDone={onDone} open />
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

/** Unlinks the copy from its live site so it can be put on another host. */
function LinkAnotherHost({ domain, live, onDone, open = false }: { domain: string; live: Live; onDone: () => void; open?: boolean }) {
  const t = useT();
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function unlink() {
    setBusy(true);
    setError(null);
    try {
      await wp.unlinkLive(domain);
      onDone();
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }
  return (
    <div className="stack tight">
      {asking ? (
        <>
          <p className="notice small">
            {t("Unlink this copy from {url}? Nothing on that host is changed or deleted, and its backups stay here. You can then put the copy on another host.", { url: live.url })}
          </p>
          <div className="row">
            <button type="button" className="btn small danger" disabled={busy} onClick={() => void unlink()}>
              {t("Unlink and choose another host")}
            </button>
            <button type="button" className="btn small" disabled={busy} onClick={() => setAsking(false)}>
              {t("Cancel")}
            </button>
          </div>
        </>
      ) : (
        <div className="row">
          <button type="button" className={open ? "btn small" : "btn small ghost"} onClick={() => setAsking(true)}>
            {t("Link to another host…")}
          </button>
        </div>
      )}
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

/** Push to and pull from the live site this copy was cloned from: changes
 * since they were last in step, or single posts and pages. */
export function LivePanel({
  domain,
  main,
  live,
  ask,
  onEditIgnore,
}: {
  domain: string;
  main: string;
  live: Live;
  ask?: LiveAsk;
  onEditIgnore?: () => void;
}) {
  const t = useT();
  const [way, setWay] = useState<WpWay>(ask?.way ?? "pull");
  const panel = useRef<HTMLElement>(null);
  useEffect(() => {
    if (ask) panel.current?.scrollIntoView({ block: "start", behavior: "smooth" });
  }, [ask]);
  const [mode, setMode] = useState<"changes" | "posts">("changes");
  const [backupsShown, setBackupsShown] = useState(false);
  // Bumped when a push or pull fails for want of a working code, so the status above checks again.
  const [linkRound, setLinkRound] = useState(0);
  const onError = useCallback((e: string) => codeProblem(e) && setLinkRound((n) => n + 1), []);
  // A copy made from backup files that was just connected with a code.
  const [connected, setConnected] = useState(false);
  if (live.route === "files" && !connected) {
    return (
      <section className="stack" aria-label={t("Live site")}>
        <h3 className="small">{t("Live site")}</h3>
        <ConnectBackupCopy domain={domain} url={live.url} onConnected={() => setConnected(true)} />
      </section>
    );
  }
  return (
    <section className="stack" aria-label={t("Live site")} ref={panel}>
      <h3 className="small">{t("Live site")}</h3>
      <p className="muted small">
        <ExternalLink url={live.url} /> · {live.synced_at ? t("last in step {date}", { date: when(live.synced_at) }) : t("never in step yet")}
      </p>
      <LiveWatch domain={domain} />
      <LiveLinkStatus domain={domain} way={way} round={linkRound} />
      <div className="stack tight">
        <div className="row" role="radiogroup" aria-label={t("Which way")}>
          <label className="row small">
            <input type="radio" checked={way === "pull"} onChange={() => setWay("pull")} />
            {t("Pull from live")}
          </label>
          <label className="row small">
            <input type="radio" checked={way === "push"} onChange={() => setWay("push")} />
            {t("Push to live")}
          </label>
        </div>
        <div className="row" role="radiogroup" aria-label={t("What to take")}>
          <label className="row small">
            <input type="radio" checked={mode === "changes"} onChange={() => setMode("changes")} />
            {t("Changes since last in step")}
          </label>
          <label className="row small">
            <input type="radio" checked={mode === "posts"} onChange={() => setMode("posts")} />
            {t("Single posts and pages")}
          </label>
        </div>
      </div>
      {mode === "changes" ? <SyncChanges key={way} domain={domain} main={main} way={way} onError={onError} onEditIgnore={onEditIgnore} /> : <LivePosts key={way} domain={domain} way={way} />}
      <details open={backupsShown} onToggle={(e) => setBackupsShown((e.target as HTMLDetailsElement).open)}>
        <summary className="small">{t("Backups of the live site")}</summary>
        {backupsShown && <LiveBackups domain={domain} />}
      </details>
    </section>
  );
}

function SyncChanges({
  domain,
  main,
  way,
  onError,
  onEditIgnore,
}: {
  domain: string;
  main: string;
  way: WpWay;
  onError: (error: string) => void;
  onEditIgnore?: () => void;
}) {
  const t = useT();
  const [list, setList] = useState<WpSyncChanges | null>(null);
  const [files, setFiles] = useState<Set<string>>(new Set());
  const [switches, setSwitches] = useState<Set<string>>(new Set());
  const [settings, setSettings] = useState<Set<string>>(new Set());
  const [level, setLevel] = useState<WpMergeLevel>("code");
  const [typed, setTyped] = useState("");
  // An Everything push over live posts and comments that changed, ticked by hand.
  const [replaceLive, setReplaceLive] = useState(false);
  // A push that broke off half-way: what was sent stays, Continue sends the rest.
  const [paused, setPaused] = useState<WpPausedPush | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [error, setError] = useState<string | null>(null);
  const [pushed, setPushed] = useState<WpPushed | null>(null);
  const [pulled, setPulled] = useState<WpPulled | null>(null);
  const [undone, setUndone] = useState(false);
  const [progress, setProgress] = useSyncProgress(domain);
  // The push or pull running, or the last one: what it set out to do and how long it took.
  const [running, setRunning] = useState<SyncPlan | null>(null);
  const [took, setTook] = useState<number | null>(null);
  const push = way === "push";
  const name = main.split(".")[0];

  const lookForPaused = () => {
    if (push)
      wp.pushPaused(domain)
        .then(setPaused)
        .catch(() => setPaused(null));
  };
  useEffect(lookForPaused, [domain, push]);

  async function work<R>(label: string, job: () => Promise<R>): Promise<R | undefined> {
    setBusy(label);
    setError(null);
    setProgress(null);
    try {
      return await job();
    } catch (e) {
      setError(errorText(e));
      onError(errorText(e));
    } finally {
      setBusy(null);
      setProgress(null);
    }
  }

  async function find() {
    setRunning(null);
    setPushed(null);
    setPulled(null);
    setUndone(false);
    const l = await work(t("Comparing with the live site…"), () => wp.syncChanges(domain, way));
    if (!l) return;
    setList(l);
    const conflicts = new Set(l.files.filter((f) => f.conflict).map((f) => f.path));
    setFiles(startTicked(`${domain}:${way}`, l.files.map((f) => f.path), (p) => conflicts.has(p)));
    setSwitches(new Set(l.switches.filter((s) => !s.conflict).map((s) => s.id)));
    setSettings(new Set(l.settings.filter((s) => !s.conflict).map((s) => s.name)));
    // Posts and pages are in the database: when only the live side changed
    // them, a pull brings the live database too, as nothing here is lost.
    if (!push && l.live_content_changed && !l.local_content_changed) setLevel("everything");
  }

  function choice(): WpMergeChoice {
    return {
      level,
      files: [...files],
      switches: level === "everything" ? [] : [...switches],
      settings: level === "settings" ? [...settings] : [],
      replace_live_content: push && level === "everything" && replaceLive,
    };
  }
  // Pushing files that look like secrets waits for a yes.
  const [secretAsk, setSecretAsk] = useState<string[] | null>(null);
  async function run(sure = false) {
    if (!list) return;
    const picked = choice();
    const risky = push && !sure ? secretsIn(picked.files) : [];
    if (risky.length) {
      setSecretAsk(risky);
      return;
    }
    setSecretAsk(null);
    setRunning(syncPlan(list, picked));
    setTook(null);
    const began = Date.now();
    try {
      await send(picked);
    } finally {
      setTook((Date.now() - began) / 1000);
    }
  }
  async function send(choice: WpMergeChoice) {
    if (push) {
      const done = await work(t("Pushing…"), () => wp.push(domain, choice, typed.trim()));
      if (done) {
        setPushed(done);
        setList(null);
      } else lookForPaused();
    } else {
      const done = await work(t("Pulling…"), () => wp.pull(domain, choice));
      if (done) {
        setPulled(done);
        setList(null);
      }
    }
  }

  const nothing = list && list.files.length === 0 && list.switches.length === 0 && list.settings.length === 0;
  const contentChanged = push && level === "everything" && list?.live_content_changed;
  const contentBlocks = contentChanged && !replaceLive;

  async function goOn() {
    setTook(null);
    const began = Date.now();
    const done = await work(t("Going on with the push…"), () => wp.pushContinue(domain));
    setTook((Date.now() - began) / 1000);
    if (done) {
      setPaused(null);
      setPushed(done);
      setList(null);
    } else lookForPaused();
  }

  async function putBack() {
    const done = await work(t("Putting the live site back…"), () => wp.pushPutBack(domain).then(() => true));
    if (done) {
      setPaused(null);
      setPushed(null);
      setUndone(true);
    } else lookForPaused();
  }
  const other = push ? t("the live site") : domain;

  return (
    <div className="stack">
      <p className="muted small">
        {push
          ? t("Lists what changed on {site} since it was last in step with the live site. A backup of the live site is taken first, and the live site shows a maintenance page while it changes.", { site: domain })
          : t("Lists what changed on the live site since {site} was last in step with it. A snapshot of {site} is taken first, so the pull can be undone.", { site: domain })}
      </p>
      {paused && !busy && (
        <div className="stack tight wp-paused" role="alert">
          <p className="warn small">
            <strong>{t("A push paused half-way.")}</strong>{" "}
            {t("{sent} of {total} files are on the live site, {left} still to send. Paused {date}.", {
              sent: paused.sent,
              total: paused.to_send,
              left: Math.max(0, paused.to_send - paused.sent),
              date: when(paused.paused_at),
            })}
          </p>
          {paused.error && <p className="muted small">{paused.error}</p>}
          <p className="muted small">
            {t("The live site shows its maintenance page (WordPress lifts it by itself after 10 minutes). Continue sends only what is missing, then finishes the push; Put back restores the backup taken before it.")}
          </p>
          <div className="row wrap">
            <button type="button" className="btn primary" onClick={() => void goOn()}>
              {t("Continue the push")}
            </button>
            <button type="button" className="btn" onClick={() => void putBack()}>
              {t("Put the live site back")}
            </button>
          </div>
        </div>
      )}
      {!list && !busy && !paused && (
        <div className="row">
          <button type="button" className="btn primary" onClick={find}>
            {t("Find the changes")}
          </button>
        </div>
      )}
      {list && (
        <>
          {list.base_at > 0 && <p className="muted small">{t("Changes since {date}.", { date: when(list.base_at) })}</p>}
          {list.base_at === 0 && <p className="warn small">{t("Stackyard has no record of when this copy was last in step, so every difference is marked; you decide.")}</p>}
          {list.live_wordpress && list.local_wordpress && list.live_wordpress !== list.local_wordpress && (
            <p className="warn small">{t("WordPress is {live} on the live site and {local} here.", { live: list.live_wordpress, local: list.local_wordpress })}</p>
          )}
          {list.notes.map((n) => (
            <p key={n} className="warn small">
              {n}
            </p>
          ))}
          <IgnoredNote ignored={list.ignored ?? []} site={domain} onEdit={onEditIgnore} />
          {nothing && level !== "everything" && <p className="muted small">{t("No files, plugins or settings changed.")}</p>}
          {!push && level !== "everything" && list.live_content_changed && (
            <p className="warn small">
              {t("Posts, pages or comments changed on the live site. They are in its database: pick Everything to bring them, or Single posts and pages above to take only some.")}
            </p>
          )}
          {list.files.length > 0 && (
            <div className="stack tight">
              <h4 className="small">{t("Files")}</h4>
              <ChangeTree
                items={list.files.map(
                  (f): TreeItem => ({
                    path: f.path,
                    kind: f.conflict ? "conflict" : f.change === "added" ? "new" : f.change === "removed" ? "delete" : "changed",
                    label: f.conflict ? t("changed on both") : changeText(t, f.change),
                    bytes: f.change === "removed" ? 0 : f.bytes,
                    note: f.conflict && f.target ? t("also {change} on {site}", { change: changeText(t, f.target), site: other }) : undefined,
                  }),
                )}
                picked={files}
                onChange={(next) => {
                  setFiles(next);
                  rememberUnticked(`${domain}:${way}`, list.files.filter((f) => !f.conflict).map((f) => f.path), next);
                }}
                onIgnore={(path) => {
                  // Saved for next time; taken off this list at once.
                  ignoreForSite(domain, [path]).catch((e) => setError(errorText(e)));
                  const gone = (p: string) => p === path || p.startsWith(`${path}/`);
                  setList({ ...list, files: list.files.filter((f) => !gone(f.path)), ignored: [...(list.ignored ?? []), path] });
                  setFiles(new Set([...files].filter((p) => !gone(p))));
                }}
                label={push ? t("Files to push") : t("Files to pull")}
              />
            </div>
          )}

          <fieldset className="stack tight">
            <legend className="small">{push ? t("How much to push") : t("How much to pull")}</legend>
            <label className="row small">
              <input type="radio" checked={level === "code"} onChange={() => setLevel("code")} />
              <span>
                <strong>{t("Code")}</strong>{" "}
                {push ? t("Files, and which plugins and theme are on. The live database stays as it is.") : t("Files, and which plugins and theme are on. {site} keeps its whole database.", { site: domain })}
              </span>
            </label>
            <label className="row small">
              <input type="radio" checked={level === "settings"} onChange={() => setLevel("settings")} />
              <span>
                <strong>{t("Settings")}</strong> {t("Code, plus the settings you pick below.")}
              </span>
            </label>
            <label className="row small">
              <input type="radio" checked={level === "everything"} onChange={() => setLevel("everything")} />
              <span>
                <strong>{t("Everything")}</strong>{" "}
                {push
                  ? t("Code, plus this copy's whole database. The live site's orders, customers and payment settings are kept.")
                  : t("Code, plus the live site's whole database, with local addresses and payments in test mode.")}
              </span>
            </label>
          </fieldset>

          {level !== "everything" && <SwitchList switches={list.switches} picked={switches} onChange={setSwitches} />}
          {level === "settings" && <SettingList settings={list.settings} picked={settings} onChange={setSettings} />}

          {level === "everything" && push && (
            <div className="stack tight">
              {contentChanged && (
                <>
                  <p className="warn small">
                    {t("Posts or comments changed on the live site since {date}. Pushing everything would replace them with this copy's: pull from live first, or move single posts instead.", { date: when(list.base_at) })}
                  </p>
                  <label className="row small">
                    <input type="checkbox" checked={replaceLive} onChange={(e) => setReplaceLive(e.target.checked)} />
                    <span>{t("Replace them: push this copy's posts and comments anyway. The backup taken first keeps the live ones.")}</span>
                  </label>
                </>
              )}
              {!contentBlocks && (
                <label className="stack tight small">
                  {t("Type {name} to confirm.", { name })}
                  <input value={typed} onChange={(e) => setTyped(e.target.value)} />
                </label>
              )}
            </div>
          )}
          {level === "everything" && !push && list.local_content_changed && (
            <p className="warn small">{t("Posts or comments changed on {site} since it was last in step. Pulling everything replaces them with the live site's.", { site: domain })}</p>
          )}

          {!busy && !(nothing === true && level !== "everything") && <SyncPreview plan={syncPlan(list, choice())} site={domain} />}
          {!busy && secretAsk && (
            <SecretWarning
              files={secretAsk}
              verb="push"
              onSend={() => void run(true)}
              onUntick={() => {
                const next = new Set(files);
                for (const p of secretAsk) next.delete(p);
                setFiles(next);
                setSecretAsk(null);
              }}
              onCancel={() => setSecretAsk(null)}
            />
          )}
          {!busy && !secretAsk && !paused && push && <LookBeforePush domain={domain} />}
          {!busy && !secretAsk && !paused && (
            <div className="row">
              <button
                type="button"
                className="btn primary"
                disabled={(level === "everything" && push && (contentBlocks || typed.trim() !== name)) || (nothing === true && level !== "everything")}
                onClick={() => void run()}
              >
                {push ? t("Push to live") : t("Pull into {site}", { site: domain })}
              </button>
              <button type="button" className="btn ghost" onClick={() => setList(null)}>
                {t("Cancel")}
              </button>
            </div>
          )}
        </>
      )}
      {busy &&
        (running && busy !== t("Comparing with the live site…") ? (
          <SyncSteps plan={running} site={domain} progress={progress} onStop={() => wp.syncStop()} />
        ) : (
          <>
            <p className="muted small">{busy}</p>
            <Progress progress={progress} onStop={() => wp.syncStop()} />
          </>
        ))}
      {pushed && !undone && (
        <div className="stack tight" role="status">
          <p className="notice small">
            {t("Pushed to the live site: {files} files, {switches} plugin or theme switches, {settings} settings.", {
              files: pushed.files,
              switches: pushed.switches,
              settings: pushed.settings,
            })}
          </p>
          <p className="muted small">
            {[took !== null && t("Took {time}.", { time: duration(t, took) }), t("A backup of the live site was taken first; it is under Backups of the live site below.")]
              .filter(Boolean)
              .join(" ")}
          </p>
          {!pushed.site_answers && <p className="warn small">{t("The live site did not answer as expected afterwards. Open it; if it is broken, put the backup back.")}</p>}
          {pushed.notes.map((n) => (
            <p key={n} className="warn small">
              {n}
            </p>
          ))}
          <div className="row wrap">
            <button type="button" className="btn primary" onClick={() => void wp.openLive(domain, false).catch((e) => setError(errorText(e)))}>
              {t("Open the live site")}
            </button>
            <button type="button" className="btn" onClick={() => void wp.openLive(domain, true).catch((e) => setError(errorText(e)))}>
              {t("Open WP Admin on live")}
            </button>
            <UndoWith undo={() => wp.restoreLiveBackup(domain, pushed.backup)} onDone={() => setUndone(true)} />
          </div>
        </div>
      )}
      {pulled && !undone && (
        <div className="stack tight" role="status">
          <p className="notice small">
            {t("Pulled into {site}: {files} files, {switches} plugin or theme switches, {settings} settings.", {
              site: domain,
              files: pulled.files,
              switches: pulled.switches,
              settings: pulled.settings,
            })}
          </p>
          {pulled.notes.map((n) => (
            <p key={n} className="warn small">
              {n}
            </p>
          ))}
          {took !== null && <p className="muted small">{t("Took {time}. A snapshot of {site} was saved first.", { time: duration(t, took), site: domain })}</p>}
          <div className="row wrap">
            <button type="button" className="btn primary" onClick={() => void api.openLocalPage(`https://${domain}/`).catch((e) => setError(errorText(e)))}>
              {t("Open {site}", { site: domain })}
            </button>
            <Undo target={domain} snapshot={pulled.snapshot} onDone={() => setUndone(true)} />
          </div>
        </div>
      )}
      {undone && <p className="notice small">{push ? t("The live site is back as it was before the push.") : t("{site} is back as it was before the pull.", { site: domain })}</p>}
      {error && (
        <div className="stack tight">
          <p className="error small" role="alert">
            {error}
          </p>
          {!busy && (
            <div className="row">
              <button type="button" className="btn" onClick={() => void (list && running ? run() : find())}>
                {t("Try again")}
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/** Single posts to or from the live site. The live database is read into
 * a local copy first, so searching and previewing need no connection. */
function LivePosts({ domain, way }: { domain: string; way: WpWay }) {
  const t = useT();
  const [readAt, setReadAt] = useState<number | null | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  useBusy(busy);
  const [error, setError] = useState<string | null>(null);
  const [progress, setProgress] = useSyncProgress(domain);
  const [round, setRound] = useState(0);
  const push = way === "push";

  useEffect(() => {
    wp.liveReadAt(domain)
      .then(setReadAt)
      .catch(() => setReadAt(null));
  }, [domain]);

  async function read() {
    setBusy(true);
    setError(null);
    setProgress(null);
    try {
      setReadAt(await wp.readLive(domain));
      setRound((r) => r + 1);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
      setProgress(null);
    }
  }

  if (readAt === undefined) return null;
  const live = t("the live site");
  return (
    <div className="stack">
      <div className="row wrap">
        <p className="muted small">
          {readAt ? t("The live posts as read {date}.", { date: when(readAt) }) : t("Read the live database first to pick posts from it or see what is already there.")}
        </p>
        {!busy && (
          <button type="button" className={`btn small${readAt ? "" : " primary"}`} onClick={read}>
            {readAt ? t("Read again") : t("Read the live site")}
          </button>
        )}
      </div>
      {busy && <Progress progress={progress} onStop={() => wp.syncStop()} />}
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {readAt && !busy && (
        <MovePosts
          key={round}
          source={push ? domain : live}
          target={push ? live : domain}
          intro={
            push
              ? t("Copies the picked posts and pages to the live site with their images, categories, tags and custom fields. The live database is read again first, and a backup of it is taken.")
              : t("Copies the picked posts and pages from the live site into {site} with their images, categories, tags and custom fields. A snapshot of {site} is taken first.", { site: domain })
          }
          ops={{
            list: (search) => (push ? wp.postsList(domain, search) : wp.livePosts(domain, search)),
            plan: (choice) => wp.livePostsPlan(domain, way, choice),
            move: async (choice) => {
              const moved = await wp.livePostsMove(domain, way, choice);
              return {
                ...moved,
                undo: () => (push ? wp.restoreLiveBackup(domain, moved.undo) : wp.restoreSnapshot(domain, moved.undo)),
              };
            },
          }}
        />
      )}
    </div>
  );
}

function LiveBackups({ domain }: { domain: string }) {
  const t = useT();
  const [list, setList] = useState<WpLiveBackup[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [progress, setProgress] = useSyncProgress(domain);

  const reload = useCallback(() => {
    wp.liveBackups(domain)
      .then(setList)
      .catch((e) => setError(errorText(e)));
  }, [domain]);
  useEffect(reload, [reload]);

  async function act(id: string, job: () => Promise<void>, done: string) {
    setBusy(id);
    setError(null);
    setNotice(null);
    setProgress(null);
    try {
      await job();
      setNotice(done);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
      reload();
    }
  }

  const [nightly, setNightly] = useState<boolean | null>(null);
  useEffect(() => {
    wp.nightlyBackup(domain).then(setNightly, () => setNightly(false));
  }, [domain]);

  async function switchNightly(on: boolean) {
    setError(null);
    try {
      setNightly(await wp.setNightlyBackup(domain, on));
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (!list) return null;
  return (
    <div className="stack tight">
      <p className="muted small">{t("Taken before each push (the live database and the files the push changed), and every night when switched on (the live database).")}</p>
      <div className="row wrap between centered">
        <label className="row small">
          <input type="checkbox" checked={nightly === true} disabled={nightly === null} onChange={(e) => void switchNightly(e.target.checked)} />
          {t("Back up the live database every night at 2:30, keeping the newest 7")}
        </label>
        <button
          type="button"
          className="btn small"
          disabled={busy !== null}
          onClick={() => act("now", async () => void (await wp.liveBackupNow(domain)), t("The live database is backed up."))}
        >
          {busy === "now" ? t("Backing up…") : t("Back up now")}
        </button>
      </div>
      {list.length === 0 && <p className="muted small">{t("No backups yet.")}</p>}
      {list.map((b) => (
        <div key={b.id} className="list-row">
          <div className="stack tight">
            <span className="small">{when(b.created_at)}</span>
            <span className="muted small">
              {b.kind === "nightly"
                ? `${size(b.bytes)} · ${t("Nightly: database")}`
                : `${size(b.bytes)} · ${b.saved.length === 1 ? t("1 file") : t("{count} files", { count: b.saved.length })}`}
            </span>
          </div>
          <div className="row">
            <button
              type="button"
              className="btn small"
              disabled={busy !== null}
              onClick={() => act(b.id, () => wp.restoreLiveBackup(domain, b.id), t("The live site is back as it was on {date}.", { date: when(b.created_at) }))}
            >
              {busy === b.id ? t("Putting it back…") : t("Put back on live")}
            </button>
            <button type="button" className="btn small ghost" disabled={busy !== null} onClick={() => act(b.id, () => wp.removeLiveBackup(domain, b.id), t("Backup removed."))}>
              {t("Remove")}
            </button>
          </div>
        </div>
      ))}
      {busy && <Progress progress={progress} onStop={() => wp.syncStop()} />}
      {notice && <p className="notice small">{notice}</p>}
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
