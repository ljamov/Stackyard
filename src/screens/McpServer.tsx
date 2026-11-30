import { useCallback, useEffect, useState } from "react";
import { McpPermissions } from "../components/McpPermissions";
import { api, errorText, type AiApp, type McpActivity, type McpStatus, type McpTool } from "../lib/api";
import { useT } from "../lib/i18n";
import { useActive } from "../lib/tabLife";

export function McpServer() {
  const t = useT();
  const [status, setStatus] = useState<McpStatus | null>(null);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(() => {
    api
      .mcpStatus()
      .then((s) => {
        setStatus(s);
        setError(null);
      })
      .catch((e) => setError(errorText(e)));
  }, []);

  // AI tools work while this screen is open; show what they do as they do it.
  const shown = useActive();
  useEffect(() => {
    if (!shown) return;
    reload();
    const timer = setInterval(reload, 5000);
    return () => clearInterval(timer);
  }, [reload, shown]);

  async function toggle(tool: McpTool) {
    try {
      setStatus(await api.setMcpTool(tool.name, !tool.allowed));
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  }

  const titles = Object.fromEntries((status?.tools ?? []).map((t) => [t.name, t.title]));

  return (
    <>
      <header className="page-header">
        <div>
          <h1>{t("MCP server")}</h1>
          <p className="muted">
            {t(
              "AI coding tools such as Claude Code and Cursor can see your sites, services and logs. They change something, or read what is in your databases, only with the tools you allow here or in Settings.",
            )}
          </p>
        </div>
      </header>

      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}

      <section aria-labelledby="mcp-connect" className="card stack">
        <h2 id="mcp-connect">Connect an AI tool</h2>
        {status && !status.setup && (
          <p className="notice">
            The stackyard command-line program was not found next to the app, so AI tools have nothing to start. Reinstall
            Stackyard to get it back.
          </p>
        )}
        {status?.setup && <AiApps />}
        {status?.setup && (
          <details>
            <summary className="small">{t("Or add it by hand")}</summary>
            <Snippet label="Claude Code: run this in a terminal" text={status.setup.claude_code} />
            <Snippet
              label="Cursor, Claude Desktop, Windsurf and others: add this to the tool's MCP settings"
              text={status.setup.json}
            />
          </details>
        )}
      </section>

      <section aria-labelledby="mcp-tools" className="card">
        <h2 id="mcp-tools">What AI tools may do</h2>
        {status && (
          <label className="row centered">
            <input
              type="checkbox"
              checked={status.ask_first}
              onChange={(e) =>
                api
                  .setMcpAskFirst(e.target.checked)
                  .then(setStatus)
                  .catch((err) => setError(errorText(err)))
              }
            />
            <span>
              {t("Ask me first before an AI tool changes data in a database, merges or deletes a staging copy, runs WP-CLI or runs tests")}
            </span>
          </label>
        )}
        <McpPermissions tools={status?.tools ?? []} onToggle={toggle} />
      </section>

      <section aria-labelledby="mcp-activity" className="card">
        <h2 id="mcp-activity">Recent activity</h2>
        {status && status.activity.length === 0 && <p className="muted">No AI tool has used Stackyard yet.</p>}
        {status?.activity.map((a, i) => <ActivityRow key={`${a.at}-${i}`} entry={a} title={titles[a.tool] ?? a.tool} />)}
      </section>
    </>
  );
}

/** One click per AI app: Stackyard is written into (or taken out of) its MCP settings file. */
function AiApps() {
  const t = useT();
  const [apps, setApps] = useState<AiApp[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.aiApps().then(setApps).catch((e) => setError(errorText(e)));
  }, []);

  async function change(app: AiApp, add: boolean) {
    setBusy(app.id);
    setError(null);
    try {
      const next = add ? await api.addToAiApp(app.id) : await api.removeFromAiApp(app.id);
      setApps((all) => all.map((a) => (a.id === next.id ? next : a)));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="stack tight">
      <p className="muted small">{t("Adds Stackyard to the app's MCP settings; restart the app to see it. Other settings in the file are kept.")}</p>
      <ul className="ai-apps">
        {apps.map((a) => (
          <li key={a.id} className="row between centered">
            <div className="grow">
              <div>
                {a.name}
                {a.added && !a.outdated && <span className="badge ok-badge">{t("Added")}</span>}
                {a.outdated && <span className="badge">{t("Points to another copy")}</span>}
                {!a.found && !a.added && <span className="muted small"> · {t("not found on this computer")}</span>}
              </div>
              <div className="mono muted small">{a.file}</div>
            </div>
            {a.added && !a.outdated ? (
              <button type="button" className="btn ghost small" disabled={busy !== null} onClick={() => change(a, false)}>
                {t("Remove")}
              </button>
            ) : (
              <button type="button" className="btn small" disabled={busy !== null} onClick={() => change(a, true)}>
                {busy === a.id ? t("Adding…") : a.outdated ? t("Update") : t("Add")}
              </button>
            )}
          </li>
        ))}
      </ul>
      {error && <p className="error small">{error}</p>}
    </div>
  );
}

function Snippet({ label, text }: { label: string; text: string }) {
  const [copied, setCopied] = useState(false);
  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  }
  return (
    <div className="stack tight">
      <div className="row between">
        <span className="small muted">{label}</span>
        <button type="button" className="btn ghost small" onClick={copy}>
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
      <pre className="code mono log">{text}</pre>
    </div>
  );
}

function ActivityRow({ entry, title }: { entry: McpActivity; title: string }) {
  const time = new Date(entry.at).toLocaleString();
  return (
    <div className="version-row">
      <div className="stack tight">
        <div className="row wrap">
          <span className="strong">{title}</span>
          {entry.summary && <span className="mono small">{entry.summary}</span>}
        </div>
        <div className="muted small">
          {entry.client} · <time dateTime={new Date(entry.at).toISOString()}>{time}</time>
        </div>
        {entry.error && <div className="error small">{entry.error}</div>}
      </div>
      <span className={entry.ok ? "status ok" : "status error"}>
        <span className={entry.ok ? "dot ok" : "dot error"} aria-hidden="true" />
        {entry.ok ? "Done" : "Refused or failed"}
      </span>
    </div>
  );
}
