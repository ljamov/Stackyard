import { useEffect, useMemo, useState } from "react";
import { api, errorText, type AiTool, type CopyInfo, type Site } from "../lib/api";
import { useT } from "../lib/i18n";
import { useLoad } from "../lib/useLoad";
import { agentNotices, screenOf, setAgentNotices, showSession, startAgent, useTerminal, type TerminalSession } from "../lib/terminal";
import { AgentLogo, agentLine } from "../components/TerminalPane";
import { CopyReview } from "../components/WorkCopies";
import { ExternalLink } from "../components/ExternalLink";
import { AiSpend } from "../components/AiSpend";
import { useShown } from "../lib/tabLife";

/** The last lines a terminal printed, without blank ones at the end. */
function lastLines(key: number, count: number): string[] {
  const screen = screenOf(key);
  if (!screen) return [];
  const buffer = screen.term.buffer.active;
  const lines: string[] = [];
  for (let y = buffer.length - 1; y >= 0 && lines.length < count; y--) {
    const text = buffer.getLine(y)?.translateToString(true) ?? "";
    if (text.trim() || lines.length > 0) lines.unshift(text);
  }
  return lines;
}

function since(ms: number) {
  const minutes = Math.floor((Date.now() - ms) / 60_000);
  if (minutes < 1) return "<1 min";
  if (minutes < 60) return `${minutes} min`;
  return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/**
 * AI coding agents side by side: each in a site, or in a copy of one so
 * several can work at once without touching the site, with what each is
 * doing, its last lines, and its copy's changes to review and merge.
 */
export function Agents() {
  const t = useT();
  const shown = useShown();
  const terminal = useTerminal();
  const sites = useLoad(api.listSites, []);
  const [tools, setTools] = useState<AiTool[]>([]);
  const [copies, setCopies] = useState<CopyInfo[]>([]);
  const [site, setSite] = useState("");
  const [tool, setTool] = useState("claude");
  const [inCopy, setInCopy] = useState(true);
  const [copyName, setCopyName] = useState("");
  const [task, setTask] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [review, setReview] = useState<string | null>(null);
  const [, setTick] = useState(0);
  const [notices, setNotices] = useState(agentNotices);

  useEffect(() => {
    api.aiTools().then(setTools).catch(() => setTools([]));
    api.copiesList(null).then(setCopies).catch(() => setCopies([]));
  }, []);
  // The cards' last lines follow the terminals while the screen shows.
  useEffect(() => {
    if (!shown) return;
    const timer = setInterval(() => setTick((n) => n + 1), 1000);
    return () => clearInterval(timer);
  }, [shown]);

  const list: Site[] = sites.data;
  const chosen = list.find((s) => s.domain === site) ?? list[0];
  const wordpress = chosen?.framework === "WordPress" || chosen?.framework === "WooCommerce";
  const installed = tools.filter((x) => x.installed);
  const offered = installed.length > 0 ? installed : tools;
  const command = offered.find((x) => x.id === tool)?.command ?? offered[0]?.command ?? "claude";
  const running = terminal.sessions.filter((s) => s.agent);
  const nextName = useMemo(() => {
    const taken = new Set(copies.map((c) => c.domain));
    for (let n = 1; n < 100; n++) if (!taken.has(`agent-${n}.${chosen?.domain}`)) return `agent-${n}`;
    return "agent";
  }, [copies, chosen?.domain]);
  const copyFor = (s: TerminalSession) => copies.find((c) => c.domain === s.label);

  async function start() {
    if (!chosen) return;
    setError(null);
    try {
      let folder = chosen.path;
      let label = chosen.domain;
      if (inCopy && !wordpress) {
        setBusy(t("Making a copy of {site}…", { site: chosen.domain }));
        const made = await api.copyCreate({ parent: chosen.domain, name: (copyName || nextName).trim(), database: true });
        setCopies(await api.copiesList(null));
        folder = made.folder;
        label = made.domain;
      }
      setBusy(t("Starting the agent…"));
      await startAgent(folder, label, command, task);
      setTask("");
      setCopyName("");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  return (
    <>
      <header className="page-header">
        <div>
          <h1>{t("Agents")}</h1>
          <p className="muted">
            {t("Run AI coding agents side by side, each on its own copy of a site with its own address and database, so they never get in each other's way. Review what each one changed and merge it when it's right. Works with any kind of site.")}
          </p>
        </div>
      </header>

      <section className="card stack" aria-labelledby="agent-new">
        <h2 id="agent-new">{t("New agent")}</h2>
        <div className="row wrap bottom">
          <div className="field grow">
            <label htmlFor="agent-site">{t("Site")}</label>
            <select id="agent-site" value={chosen?.domain ?? ""} onChange={(e) => setSite(e.target.value)}>
              {list.map((s) => (
                <option key={s.domain} value={s.domain}>
                  {s.domain}
                </option>
              ))}
            </select>
          </div>
          <div className="field">
            <label htmlFor="agent-tool">{t("Agent")}</label>
            <select id="agent-tool" value={tool} onChange={(e) => setTool(e.target.value)}>
              {offered.map((x) => (
                <option key={x.id} value={x.id}>
                  {x.name}
                  {x.installed ? "" : ` (${t("not installed")})`}
                </option>
              ))}
            </select>
          </div>
        </div>
        <div className="field">
          <label htmlFor="agent-task">{t("Task")}</label>
          <textarea
            id="agent-task"
            rows={3}
            placeholder={t("e.g. Redesign the home page hero: bigger heading, one clear button")}
            value={task}
            onChange={(e) => setTask(e.target.value)}
          />
        </div>
        {wordpress ? (
          <p className="muted small">{t("WordPress agents work on the site itself here; make a staging in WordPress › Environments to give one its own copy.")}</p>
        ) : (
          <label className="row small">
            <input type="checkbox" checked={inCopy} onChange={(e) => setInCopy(e.target.checked)} />
            {t("Work on a new copy")}
            {inCopy && (
              <>
                <input
                  aria-label={t("Copy name")}
                  className="mono"
                  value={copyName}
                  placeholder={nextName}
                  onChange={(e) => setCopyName(e.target.value.toLowerCase())}
                />
                <span className="mono muted">.{chosen?.domain}</span>
              </>
            )}
          </label>
        )}
        {installed.length === 0 && <p className="warn small">{t("No AI tool is installed yet; install one in AI tools first.")}</p>}
        <div className="row">
          <button type="button" className="btn primary" disabled={!chosen || busy !== null} onClick={() => void start()}>
            {busy ?? t("Start agent")}
          </button>
        </div>
        {error && (
          <p role="alert" className="error small">
            {error}
          </p>
        )}
      </section>

      <label className="row small">
        <input
          type="checkbox"
          checked={notices}
          onChange={(e) => {
            setAgentNotices(e.target.checked);
            setNotices(e.target.checked);
          }}
        />
        {t("Show a Windows notice when an agent stops and waits while Stackyard is in the background")}
      </label>

      {running.length === 0 ? (
        <p className="muted">{t("No agents running. Agents started in any terminal show here too.")}</p>
      ) : (
        <div className="agent-board">
          {running.map((s) => {
            const agent = s.agent!;
            const copy = copyFor(s);
            return (
              <article key={s.key} className="card stack agent-card" data-state={agent.state}>
                <header className="agent-card-head">
                  <span className="stack tight">
                    <span className="strong">{s.label ?? t("Home folder")}</span>
                    <span className="small muted">
                      {agentLine(t, agent)} · {since(agent.since)}
                    </span>
                  </span>
                  <span className="agent-card-logo" title={agent.name}>
                    <AgentLogo tool={agent.tool} />
                  </span>
                </header>
                <pre className="agent-card-lines mono small">{lastLines(s.key, 8).join("\n") || " "}</pre>
                <div className="row wrap">
                  <button type="button" className="btn small" onClick={() => showSession(s.key)}>
                    {agent.state === "waiting" ? t("Answer") : t("Open terminal")}
                  </button>
                  {copy && (
                    <>
                      <button type="button" className="btn small ghost" onClick={() => setReview(review === copy.domain ? null : copy.domain)}>
                        {review === copy.domain ? t("Close") : t("Review and merge")}
                      </button>
                      <ExternalLink url={`https://${copy.domain}`} className="small mono" />
                    </>
                  )}
                </div>
                {copy && review === copy.domain && (
                  <CopyReview
                    copy={copy}
                    onGone={() => {
                      setReview(null);
                      void api.copiesList(null).then(setCopies);
                    }}
                  />
                )}
              </article>
            );
          })}
        </div>
      )}

      <AiSpend />
    </>
  );
}
