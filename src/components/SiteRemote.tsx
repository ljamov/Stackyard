import "./site-views.css";
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { Keep, useBusy, useRememberedTab } from "../lib/tabLife";
import {
  api,
  errorText,
  type GitStatus,
  type PlannedFile,
  type RemoteConnection,
  type RemoteConnections,
  type RemoteInput,
  type RemoteListing,
  type RemoteProgress,
  type RemoteProtocol,
  type RemoteTest,
  type Site,
  type TransferCompare,
  type TransferDirection,
  type TransferOutcome,
  type TransferPlan,
} from "../lib/api";
import { useModules } from "../lib/modules";
import { useT } from "../lib/i18n";
import type { WpEnvironment } from "../lib/wordpress";
import { LiveSiteTab, type LiveAsk } from "./wordpress/Live";
import { InstallOnHost } from "./wordpress/InstallOnHost";
import { Tip, TipMark } from "./Tip";
import { ConnectionCheck } from "./ConnectionCheck";
import { IgnoredNote, SiteIgnoreList, ignoreForSite } from "./IgnoreList";
import { ChangeTree, type TreeItem } from "./ChangeTree";

type WpLive = NonNullable<WpEnvironment["live"]>;

const PROTOCOLS: { value: RemoteProtocol; label: string }[] = [
  { value: "sftp", label: "SFTP (SSH)" },
  { value: "ftps", label: "FTPS (FTP with TLS)" },
  { value: "ftp", label: "FTP (not encrypted)" },
  { value: "plugin", label: "Stackyard Connect plugin (no FTP)" },
];

const DEFAULT_SKIP = [".git", "node_modules", ".DS_Store", "Thumbs.db", ".env"];

function size(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
}

function plural(n: number, one: string, many = `${one}s`) {
  return `${n} ${n === 1 ? one : many}`;
}

/** Remote servers and Git for one site, shown in its Servers & Git tab. A
 * copy of a live WordPress site also gets Live site, to push and pull; a
 * WordPress site that isn't one yet gets it to be put on a host. */
export function SiteRemote({
  site,
  live,
  liveAsk,
  onLinked,
}: {
  site: Site;
  live?: WpLive | null;
  liveAsk?: LiveAsk | null;
  /** The site was put on a host and is now a copy of it. */
  onLinked?: () => void;
}) {
  const { isOn } = useModules();
  const t = useT();
  const wordpress = site.framework === "WordPress" || site.framework === "WooCommerce";
  const tabs = [(live || wordpress) && isOn("wordpress") && "Live site", isOn("remote") && "Servers", isOn("git") && "Git"].filter(Boolean) as string[];
  const [tab, setTab] = useRememberedTab(`remote:${site.domain}`, liveAsk ? "Live site" : "");
  const [ignoreOpen, setIgnoreOpen] = useState(false);
  const editIgnore = () => setIgnoreOpen(true);
  useEffect(() => {
    if (liveAsk) setTab("Live site");
  }, [liveAsk]);
  if (tabs.length === 0) {
    return <p className="muted small">Turn on Remote servers or Git in Settings › Modules.</p>;
  }
  const shown = tabs.includes(tab) ? tab : tabs[0];
  const label = (x: string) => (x === "Live site" ? t("Live site") : x);

  return (
    <div className="stack remote-panel">
      {tabs.length > 1 && (
        <div className="wp-tabs" role="tablist" aria-label="Connect with">
          {tabs.map((x) => (
            <button key={x} type="button" role="tab" className="wp-tab" aria-selected={shown === x} onClick={() => setTab(x)}>
              {label(x)}
            </button>
          ))}
        </div>
      )}
      {shown === "Servers" && (site.framework === "WordPress" || site.framework === "WooCommerce") && (
        <p className="muted small">
          {live && isOn("wordpress")
            ? "Upload and Download copy files only, and leave each side's wp-config.php alone. Posts, pages and settings are in the database: to bring them from the live site, use Live site."
            : "Upload and Download copy files only, and leave each side's wp-config.php alone. Posts, pages and settings are in the database."}
        </p>
      )}
      {(shown === "Servers" || (shown === "Live site" && live)) && (
        <SiteIgnoreList site={site.domain} open={ignoreOpen} onOpen={setIgnoreOpen} />
      )}
      {tabs.includes("Live site") && live && (
        <Keep shown={shown === "Live site"}>
          <LiveSiteTab domain={site.domain} live={live} ask={liveAsk} onEditIgnore={editIgnore} />
        </Keep>
      )}
      {tabs.includes("Live site") && !live && (
        <Keep shown={shown === "Live site"}>
          <InstallOnHost site={site} onInstalled={() => onLinked?.()} />
        </Keep>
      )}
      {tabs.includes("Servers") && (
        <Keep shown={shown === "Servers"}>
          <Servers site={site} onEditIgnore={editIgnore} />
        </Keep>
      )}
      {tabs.includes("Git") && (
        <Keep shown={shown === "Git"}>
          <Git site={site} />
        </Keep>
      )}
    </div>
  );
}

function Servers({ site, onEditIgnore }: { site: Site; onEditIgnore: () => void }) {
  const [data, setData] = useState<RemoteConnections | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<RemoteConnection | "new" | null>(null);

  const reload = useCallback(() => {
    api
      .remoteConnections(site.domain)
      .then((d) => {
        setData(d);
        setError(null);
      })
      .catch((e) => setError(errorText(e)));
  }, [site.domain]);
  useEffect(reload, [reload]);

  if (!data) return error ? <p className="error small">{error}</p> : <p className="muted small">Loading…</p>;
  return (
    <div className="stack">
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {data.connections.length === 0 && !editing && (
        <p className="muted">
          Connect this site to a server to upload and download its files. SFTP works with Cloudways, most hosts and
          any VPS; FTP works with almost every shared host.
        </p>
      )}
      {data.connections.map((c) =>
        editing !== "new" && editing?.id === c.id ? (
          <ConnectionForm
            key={c.id}
            site={site}
            existing={c}
            secretStore={data.secret_store}
            onSaved={(d) => {
              setData(d);
              setEditing(null);
            }}
            onCancel={() => setEditing(null)}
          />
        ) : (
          <ConnectionCard
            key={c.id}
            connection={c}
            onEditIgnore={onEditIgnore}
            onEdit={() => setEditing(c)}
            onChanged={setData}
            onError={setError}
          />
        ),
      )}
      {editing === "new" ? (
        <ConnectionForm
          site={site}
          existing={null}
          secretStore={data.secret_store}
          onSaved={(d) => {
            setData(d);
            setEditing(null);
          }}
          onCancel={() => setEditing(null)}
        />
      ) : (
        <div>
          <button type="button" className="btn" onClick={() => setEditing("new")}>
            Add a server
          </button>
        </div>
      )}
    </div>
  );
}

function ConnectionForm({
  site,
  existing,
  secretStore,
  onSaved,
  onCancel,
}: {
  site: Site;
  existing: RemoteConnection | null;
  secretStore: string;
  onSaved: (d: RemoteConnections) => void;
  onCancel: () => void;
}) {
  const [form, setForm] = useState<RemoteInput>(() => ({
    site: site.domain,
    name: existing?.name ?? "Production",
    protocol: existing?.protocol ?? "sftp",
    host: existing?.host ?? "",
    port: existing?.port ?? null,
    user: existing?.user ?? "",
    key_file: existing?.key_file ?? null,
    remote_dir: existing?.remote_dir ?? "",
    local_dir: existing?.local_dir ?? "",
    skip: existing?.skip ?? DEFAULT_SKIP,
    password: null,
  }));
  const [useKey, setUseKey] = useState(Boolean(existing?.key_file));
  const [skipText, setSkipText] = useState((existing?.skip ?? DEFAULT_SKIP).join(", "));
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  useBusy(saving);
  const set = <K extends keyof RemoteInput>(key: K, value: RemoteInput[K]) => setForm((f) => ({ ...f, [key]: value }));
  const id = existing?.id ?? "new";
  const defaultPort = form.protocol === "sftp" ? 22 : 21;
  const plugin = form.protocol === "plugin";

  async function browseKey() {
    const [file] = await api.pickFiles("Select your private key", form.key_file ?? undefined, false);
    if (file) set("key_file", file);
  }

  async function save(e: FormEvent) {
    e.preventDefault();
    setSaving(true);
    try {
      const input: RemoteInput = {
        ...form,
        key_file: form.protocol === "sftp" && useKey ? form.key_file : null,
        skip: skipText
          .split(/[,\n]/)
          .map((s) => s.trim())
          .filter(Boolean),
      };
      onSaved(await api.remoteSave(existing?.id ?? null, input));
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <form className="card stack form remote-form" onSubmit={save} aria-label={existing ? `Edit ${existing.name}` : "New server"}>
      <h3>{existing ? `Edit ${existing.name}` : "New server"}</h3>
      <div className="form-grid">
        <div className="field has-tip">
          <label htmlFor={`r-name-${id}`}>
            Name
            <TipMark />
          </label>
          <input
            id={`r-name-${id}`}
            value={form.name}
            placeholder="Production"
            required
            aria-describedby={`r-name-tip-${id}`}
            onChange={(e) => set("name", e.target.value)}
          />
          <Tip id={`r-name-tip-${id}`}>
            Any name you like, so you can tell your servers apart, e.g. Production or Staging.
          </Tip>
        </div>
        <div className="field has-tip">
          <label htmlFor={`r-proto-${id}`}>
            Connect with
            <TipMark />
          </label>
          <select
            id={`r-proto-${id}`}
            value={form.protocol}
            aria-describedby={`r-proto-tip-${id}`}
            onChange={(e) => {
              const protocol = e.target.value as RemoteProtocol;
              setForm((f) => ({ ...f, protocol, port: null }));
            }}
          >
            {PROTOCOLS.map((p) => (
              <option key={p.value} value={p.value}>
                {p.label}
              </option>
            ))}
          </select>
          <Tip id={`r-proto-tip-${id}`}>
            Your host's control panel says which it offers. SFTP is the safest and works on VPS servers and Cloudways.
            FTPS is FTP with encryption. Plain FTP works almost everywhere but is not encrypted. Without any of them, a
            WordPress site with the Stackyard Connect plugin works through a connection code.
          </Tip>
        </div>
        {!plugin && (
          <>
        <div className="field has-tip">
          <label htmlFor={`r-host-${id}`}>
            Server address
            <TipMark />
          </label>
          <input
            id={`r-host-${id}`}
            className="mono"
            value={form.host}
            placeholder="203.0.113.10 or ftp.example.com"
            required
            aria-describedby={`r-host-tip-${id}`}
            onChange={(e) => set("host", e.target.value)}
          />
          <Tip id={`r-host-tip-${id}`}>
            The server's IP address or host name, without ftp:// or https://. You find it in your host's panel, often
            under FTP or SSH access.
          </Tip>
        </div>
        <div className="field has-tip">
          <label htmlFor={`r-port-${id}`}>
            Port
            <TipMark />
          </label>
          <input
            id={`r-port-${id}`}
            className="mono"
            inputMode="numeric"
            value={form.port ?? ""}
            placeholder={`${defaultPort} (usual for ${form.protocol === "sftp" ? "SFTP" : "FTP"})`}
            aria-describedby={`r-port-tip-${id}`}
            onChange={(e) => {
              const digits = e.target.value.replace(/\D/g, "");
              set("port", digits ? Number(digits) : null);
            }}
          />
          <Tip id={`r-port-tip-${id}`}>
            Leave empty for the usual port ({defaultPort}). Only fill it in if your host gave you a different one.
          </Tip>
        </div>
        <div className="field has-tip">
          <label htmlFor={`r-user-${id}`}>
            User name
            <TipMark />
          </label>
          <input
            id={`r-user-${id}`}
            className="mono"
            value={form.user}
            placeholder={form.protocol === "sftp" ? "e.g. master_abc or root" : "e.g. you@example.com"}
            required
            autoComplete="off"
            aria-describedby={`r-user-tip-${id}`}
            onChange={(e) => set("user", e.target.value)}
          />
          <Tip id={`r-user-tip-${id}`}>
            The {form.protocol === "sftp" ? "SFTP or SSH" : "FTP"} user from your host's panel, not your login for the
            host's website.
          </Tip>
        </div>
          </>
        )}
        <div className="field has-tip">
          <label htmlFor={`r-pass-${id}`}>
            {plugin ? "Connection code" : useKey && form.protocol === "sftp" ? "Key passphrase" : "Password"}
            <TipMark />
          </label>
          <input
            id={`r-pass-${id}`}
            type="password"
            autoComplete="new-password"
            value={form.password ?? ""}
            placeholder={
              existing?.has_password
                ? "Saved; type to change"
                : plugin
                  ? "stackyard-connect:…"
                  : useKey
                    ? "Only if the key has one"
                    : "The user's password"
            }
            aria-describedby={`r-pass-tip-${id}`}
            onChange={(e) => set("password", e.target.value)}
          />
          <Tip id={`r-pass-tip-${id}`}>
            {plugin &&
              "Make it under Tools › Stackyard Connect on the live site; tick the box there to allow push. "}
            Kept in {secretStore}, never in Stackyard's files.
            {existing?.has_password && " Leave it empty to keep the saved one."}
          </Tip>
        </div>
        <div className="field has-tip">
          <label htmlFor={`r-rdir-${id}`}>
            Folder on the server
            <TipMark />
          </label>
          <input
            id={`r-rdir-${id}`}
            className="mono"
            value={form.remote_dir}
            placeholder={plugin ? "Empty = WordPress's folder" : "Empty = where you land after logging in"}
            aria-describedby={`r-rdir-tip-${id}`}
            onChange={(e) => set("remote_dir", e.target.value)}
          />
          <Tip id={`r-rdir-tip-${id}`}>
            The folder on the server that matches this site's folder, usually where index.php or index.html is. Start
            with / for a full path, like <span className="mono">/var/www/html</span>. Without / it is inside the folder
            you land in, like <span className="mono">public_html</span>. On Cloudways:{" "}
            <span className="mono">/home/master/applications/&lt;app folder&gt;/public_html</span>. Use Test, then
            Browse files, to look around.
          </Tip>
        </div>
        <div className="field has-tip">
          <label htmlFor={`r-ldir-${id}`}>
            Part of the site folder
            <TipMark />
          </label>
          <input
            id={`r-ldir-${id}`}
            className="mono"
            value={form.local_dir}
            placeholder="Empty = the whole site folder"
            aria-describedby={`r-ldir-tip-${id}`}
            onChange={(e) => set("local_dir", e.target.value)}
          />
          <Tip id={`r-ldir-tip-${id}`}>
            Only sync one folder inside the site, like <span className="mono">wp-content/themes/my-theme</span> or{" "}
            <span className="mono">public</span>. Leave it empty to sync the whole site folder.
          </Tip>
        </div>
      </div>
      {form.protocol === "sftp" && (
        <div className="stack tight">
          <label className="check" title="Use a key file instead of a password, if your server is set up for it">
            <input type="checkbox" checked={useKey} onChange={(e) => setUseKey(e.target.checked)} />
            Log in with an SSH key instead of a password
          </label>
          {useKey && (
            <div className="row folder-input">
              <input
                aria-label="Private key file"
                className="mono grow"
                value={form.key_file ?? ""}
                placeholder="~/.ssh/id_ed25519"
                title="Your private key file (the one without .pub)"
                onChange={(e) => set("key_file", e.target.value)}
              />
              <button type="button" className="btn" onClick={browseKey}>
                Browse…
              </button>
            </div>
          )}
        </div>
      )}
      <div className="field has-tip">
        <label htmlFor={`r-skip-${id}`}>
          Never transfer
          <TipMark />
        </label>
        <input
          id={`r-skip-${id}`}
          className="mono"
          value={skipText}
          placeholder=".git, node_modules, *.log"
          aria-describedby={`r-skip-tip-${id}`}
          onChange={(e) => setSkipText(e.target.value)}
        />
        <Tip id={`r-skip-tip-${id}`}>
          These are never uploaded, downloaded or deleted. A name like <span className="mono">node_modules</span> or{" "}
          <span className="mono">*.log</span> matches anywhere; a path like{" "}
          <span className="mono">storage/logs</span> matches from the top of the folder.
        </Tip>
        <span className="muted small">Separated by commas.</span>
      </div>
      {form.protocol === "ftp" && (
        <p className="warn small">Plain FTP sends your password and files unencrypted. Use SFTP or FTPS if the host offers them.</p>
      )}
      <p className="muted small">
        Cloudways: use the server's Public IP, your application's SFTP user, and{" "}
        <span className="mono">/home/master/applications/&lt;app folder&gt;/public_html</span>. Passwords are kept in{" "}
        {secretStore}, not in Stackyard's files.
      </p>
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      <div className="row">
        <button type="submit" className="btn primary" disabled={saving}>
          {saving ? "Saving…" : "Save"}
        </button>
        <button type="button" className="btn ghost" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </form>
  );
}

type Job =
  | { kind: "planning"; direction: TransferDirection; compare: TransferCompare; del: boolean }
  | { kind: "plan"; plan: TransferPlan; compare: TransferCompare; del: boolean }
  | { kind: "running"; total: number }
  | { kind: "done"; outcome: TransferOutcome; direction: TransferDirection };

function ConnectionCard({
  connection: c,
  onEdit,
  onChanged,
  onError,
  onEditIgnore,
}: {
  connection: RemoteConnection;
  onEditIgnore: () => void;
  onEdit: () => void;
  onChanged: (d: RemoteConnections) => void;
  onError: (e: string | null) => void;
}) {
  const [test, setTest] = useState<RemoteTest | "testing" | null>(null);
  const [job, setJob] = useState<Job | null>(null);
  useBusy(job !== null || test === "testing");
  const [progress, setProgress] = useState<RemoteProgress | null>(null);
  const [browsing, setBrowsing] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const label = PROTOCOLS.find((p) => p.value === c.protocol)?.label ?? c.protocol;

  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    api
      .onRemoteProgress((p) => {
        if (p.id === c.id) setProgress(p);
      })
      .then((unsubscribe) => (cancelled ? unsubscribe() : (off = unsubscribe)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, [c.id]);

  async function runTest() {
    setTest("testing");
    try {
      setTest(await api.remoteTest(c.id));
    } catch (e) {
      setTest({ start_dir: null, error: errorText(e), certificate: null, key_changed: false });
    }
  }

  async function trust(fingerprint: string | null) {
    try {
      onChanged(await api.remoteTrust(c.id, fingerprint));
      await runTest();
    } catch (e) {
      onError(errorText(e));
    }
  }

  async function plan(direction: TransferDirection, compare: TransferCompare, del: boolean) {
    setJob({ kind: "planning", direction, compare, del });
    setProgress(null);
    try {
      const result = await api.remotePlan(c.id, direction, compare, del, null);
      setJob({ kind: "plan", plan: result, compare, del });
    } catch (e) {
      setJob(null);
      onError(errorText(e) === "stopped" ? null : errorText(e));
    }
  }

  async function run(files: PlannedFile[], direction: TransferDirection) {
    setJob({ kind: "running", total: files.length });
    setProgress(null);
    try {
      const outcome = await api.remoteRun(c.id, files);
      setJob({ kind: "done", outcome, direction });
    } catch (e) {
      setJob(null);
      onError(errorText(e));
    }
  }

  async function remove() {
    try {
      onChanged(await api.remoteRemove(c.id));
      onError(null);
    } catch (e) {
      onError(errorText(e));
    }
  }

  const busy = job?.kind === "planning" || job?.kind === "running";
  return (
    <section className="card stack remote-card" aria-label={c.name}>
      <div className="row between wrap">
        <div className="stack tight">
          <h3>{c.name}</h3>
          <span className="muted small">
            {label} · <span className="mono">{`${c.user}@${c.host}:${c.port}`}</span>
          </span>
          <span className="mono muted small">
            {c.remote_dir || "The server's start folder"}
            {c.local_dir && ` ⇄ ${c.local_dir}/`}
          </span>
        </div>
        <div className="row wrap">
          <button
            type="button"
            className="btn small primary"
            disabled={busy}
            title="Compares the site folder with the server and lists what would be uploaded. Nothing is sent until you confirm."
            onClick={() => plan("upload", "changed", false)}
          >
            Upload changes
          </button>
          <button
            type="button"
            className="btn small"
            disabled={busy}
            title="Compares the server with the site folder and lists what would be downloaded. Nothing changes until you confirm."
            onClick={() => plan("download", "changed", false)}
          >
            Download changes
          </button>
          <button type="button" className="btn small" aria-pressed={browsing} onClick={() => setBrowsing(!browsing)}>
            {browsing ? "Hide files" : "Browse files"}
          </button>
          <button type="button" className="btn small ghost" disabled={test === "testing"} onClick={runTest}>
            {test === "testing" ? "Testing…" : "Test"}
          </button>
          <button type="button" className="btn small ghost" disabled={busy} onClick={onEdit}>
            Edit
          </button>
          {confirmRemove ? (
            <button type="button" className="btn small danger" onClick={remove}>
              Remove {c.name}?
            </button>
          ) : (
            <button type="button" className="btn small ghost" disabled={busy} onClick={() => setConfirmRemove(true)}>
              Remove
            </button>
          )}
        </div>
      </div>

      {test && test !== "testing" && (
        <TestResult id={c.id} test={test} onTrust={(fp) => trust(fp)} onForgetKey={() => trust(null)} />
      )}

      {job?.kind === "planning" && (
        <div className="row between wrap centered">
          <Comparing progress={progress?.step === "scanning" ? progress : null} />
          <button type="button" className="btn small ghost" onClick={() => api.remoteStop(c.id)}>
            Stop
          </button>
        </div>
      )}

      {job?.kind === "plan" && (
        <PlanView
          plan={job.plan}
          compare={job.compare}
          del={job.del}
          onCompare={(compare) => plan(job.plan.direction, compare, job.del)}
          onDelete={(del) => plan(job.plan.direction, job.compare, del)}
          onRun={(files) => run(files, job.plan.direction)}
          onCancel={() => setJob(null)}
          site={c.site}
          onEditIgnore={onEditIgnore}
        />
      )}

      {job?.kind === "running" && (
        <div className="stack tight">
          <div className="row between wrap centered">
            <span className="small">
              {progress?.step === "transfer"
                ? `${progress.index + 1} of ${progress.total}: ${progress.path}`
                : `Starting ${plural(job.total, "file")}…`}
            </span>
            <button type="button" className="btn small ghost" onClick={() => api.remoteStop(c.id)}>
              Stop
            </button>
          </div>
          <div className="progress" aria-hidden="true">
            <div
              className="progress-fill"
              style={{
                width:
                  progress?.step === "transfer"
                    ? `${Math.round(((progress.index + (progress.size ? progress.done / progress.size : 1)) / progress.total) * 100)}%`
                    : "0%",
              }}
            />
          </div>
        </div>
      )}

      {job?.kind === "done" && <OutcomeView outcome={job.outcome} direction={job.direction} onClose={() => setJob(null)} />}

      {browsing && <Browser connection={c} disabled={busy} onRun={run} />}
    </section>
  );
}

function TestResult({
  id,
  test,
  onTrust,
  onForgetKey,
}: {
  id: string;
  test: RemoteTest;
  onTrust: (fingerprint: string) => void;
  onForgetKey: () => void;
}) {
  if (test.start_dir) {
    return (
      <p className="ok small" role="status">
        Connected. The server starts in <span className="mono">{test.start_dir}</span>.
      </p>
    );
  }
  return (
    <div className="stack tight" role="alert">
      <p className="error small">{test.error}</p>
      <ConnectionCheck run={() => api.remoteCheck(id)} onTrust={onTrust} onForgetKey={onForgetKey} />
      {test.certificate && (
        <div className="row wrap centered">
          <span className="muted small">
            Hosts often use a certificate made for their server name, not yours. Trust it only if this is your host.
          </span>
          <button type="button" className="btn small" onClick={() => onTrust(test.certificate!)}>
            Trust this certificate
          </button>
        </div>
      )}
      {test.key_changed && (
        <div className="row wrap centered">
          <span className="muted small">Only do this if you know the server was rebuilt or moved.</span>
          <button type="button" className="btn small danger" onClick={onForgetKey}>
            Trust the new key
          </button>
        </div>
      )}
    </div>
  );
}

const ACTION_LABEL: Record<PlannedFile["action"], string> = {
  upload: "Upload",
  download: "Download",
  "delete-remote": "Delete on server",
  "delete-local": "Delete here",
};

const REASON_LABEL: Record<PlannedFile["reason"], string> = {
  new: "new",
  changed: "changed",
  extra: "not on the other side",
  picked: "picked",
};

/** The "What to upload" choices; `side` is where the files go. */
function compareChoices(side: string): { value: TransferCompare; label: string; tip: string }[] {
  return [
    {
      value: "changed",
      label: "New and changed files",
      tip: `Files that are new, have a different size, or are newer than the copy ${side}. The usual choice.`,
    },
    {
      value: "newer",
      label: "Only newer files",
      tip: `Files that are new, or were changed more recently than the copy ${side}. Size is not compared.`,
    },
    {
      value: "different",
      label: "Different size or date",
      tip: `Files whose size or date differs from the copy ${side}, even if that copy is newer. Makes both sides match.`,
    },
    {
      value: "size",
      label: "Different size only",
      tip: "Files whose size differs. Dates are ignored, which helps when a server's clock or time zone is off.",
    },
    {
      value: "missing",
      label: "Only missing files",
      tip: `Only files that are not ${side} yet. Nothing that is already there is overwritten.`,
    },
    {
      value: "all",
      label: "Everything",
      tip: `Every file, even those that look the same, overwriting what is ${side}.`,
    },
  ];
}

function PlanView({
  plan,
  compare,
  del,
  onCompare,
  onDelete,
  onRun,
  onCancel,
  site,
  onEditIgnore,
}: {
  site: string;
  onEditIgnore: () => void;
  plan: TransferPlan;
  compare: TransferCompare;
  del: boolean;
  onCompare: (compare: TransferCompare) => void;
  onDelete: (del: boolean) => void;
  onRun: (files: PlannedFile[]) => void;
  onCancel: () => void;
}) {
  const upload = plan.direction === "upload";
  const [picked, setPicked] = useState<Set<string>>(() => new Set(plan.files.map((f) => f.path)));
  useEffect(() => setPicked(new Set(plan.files.map((f) => f.path))), [plan]);
  const [ignoring, setIgnoring] = useState<string | null>(null);
  const chosen = plan.files.filter((f) => picked.has(f.path));
  const copies = chosen.filter((f) => !f.action.startsWith("delete")).length;
  const deletes = chosen.length - copies;
  const chosenBytes = chosen.filter((f) => !f.action.startsWith("delete")).reduce((n, f) => n + f.size, 0);
  const items: TreeItem[] = plan.files.map((f) => ({
    path: f.path,
    kind: f.action.startsWith("delete") ? "delete" : f.reason === "new" ? "new" : f.reason === "picked" ? "picked" : "changed",
    label: f.action.startsWith("delete") ? ACTION_LABEL[f.action] : REASON_LABEL[f.reason],
    bytes: f.action.startsWith("delete") ? 0 : f.size,
  }));
  async function ignore(path: string) {
    setIgnoring(path);
    try {
      await ignoreForSite(site, [path]);
      onCompare(compare);
    } finally {
      setIgnoring(null);
    }
  }
  const choices = compareChoices(upload ? "on the server" : "in the site folder");
  const chosenCompare = choices.find((c) => c.value === compare);
  return (
    <div className="stack">
      <div className="field has-tip compare-field">
        <label htmlFor={`compare-${plan.direction}`}>
          What to {upload ? "upload" : "download"}
          <TipMark />
        </label>
        <select
          id={`compare-${plan.direction}`}
          value={compare}
          aria-describedby={`compare-tip-${plan.direction}`}
          onChange={(e) => onCompare(e.target.value as TransferCompare)}
        >
          {choices.map((c) => (
            <option key={c.value} value={c.value} title={c.tip}>
              {c.label}
            </option>
          ))}
        </select>
        <span className="muted small">{chosenCompare?.tip}</span>
        <Tip id={`compare-tip-${plan.direction}`}>
          Files that are only on the {upload ? "site folder" : "server"} side are always {upload ? "uploaded" : "downloaded"}.
          The list below updates when you change this. Files in the ignore list and in this server's Never transfer are
          always left out.
        </Tip>
      </div>
      <IgnoredNote ignored={plan.ignored} site={site} onEdit={onEditIgnore} />
      {plan.kept_apart.length > 0 && (
        <p className="muted small">
          Left as they are on each side, since the site folder and the server each need their own:{" "}
          {plan.kept_apart.join(", ")}.{upload ? "" : " Posts, pages and settings live in the database, which a download doesn't bring; for those, use the WordPress tab › Live › Pull."}
        </p>
      )}
      {plan.files.length === 0 ? (
        <p className="ok small" role="status">
          Nothing to {upload ? "upload" : "download"} with this choice ({plural(plan.unchanged, "file")} checked).
        </p>
      ) : (
        <>
          <p className="small">
            {plural(plan.files.length, "file")} differ{plan.files.length === 1 ? "s" : ""}.{" "}
            <span className="muted">
              {plural(plan.unchanged, "file")} left as they are. Untick what should stay as it is; Ignore puts a file or
              folder on this site's ignore list.
            </span>
          </p>
          <ChangeTree
            items={items}
            picked={picked}
            onChange={setPicked}
            onIgnore={ignoring ? undefined : ignore}
            label={upload ? "Files to upload" : "Files to download"}
          />
        </>
      )}
      <label className="check small">
        <input type="checkbox" checked={del} onChange={(e) => onDelete(e.target.checked)} />
        Also delete files {upload ? "on the server that are not in the site folder" : "in the site folder that are not on the server"}
      </label>
      <div className="row">
        {plan.files.length > 0 && (
          <button
            type="button"
            className={deletes > 0 ? "btn danger" : "btn primary"}
            disabled={chosen.length === 0}
            onClick={() => onRun(chosen)}
          >
            {upload ? "Upload" : "Download"} {plural(copies, "file")}
            {copies > 0 && ` (${size(chosenBytes)})`}
            {deletes > 0 && `, delete ${plural(deletes, "file")}`}
          </button>
        )}
        <button type="button" className="btn ghost" onClick={onCancel}>
          {plan.files.length > 0 ? "Cancel" : "Close"}
        </button>
      </div>
    </div>
  );
}

function OutcomeView({
  outcome,
  direction,
  onClose,
}: {
  outcome: TransferOutcome;
  direction: TransferDirection;
  onClose: () => void;
}) {
  return (
    <div className="stack tight" role="status">
      <p className={outcome.failed.length ? "warn small" : "ok small"}>
        {direction === "upload" ? "Uploaded" : "Downloaded"} {plural(outcome.done, "file")} ({size(outcome.bytes)})
        {outcome.failed.length > 0 && `; ${plural(outcome.failed.length, "file")} failed`}
        {outcome.stopped && "; stopped before the end"}.
      </p>
      {outcome.failed.slice(0, 20).map((f) => (
        <p key={f.path} className="error small">
          <span className="mono">{f.path}</span>: {f.error}
        </p>
      ))}
      <div>
        <button type="button" className="btn small ghost" onClick={onClose}>
          Close
        </button>
      </div>
    </div>
  );
}

/** `/a/b/c` inside `/a` → `b/c`; null when outside. */
function relativeTo(root: string, path: string): string | null {
  const base = root.replace(/\/+$/, "");
  if (path === base || (base === "" && path === "/")) return "";
  if (base === "" ? path.startsWith("/") : path.startsWith(`${base}/`)) return path.slice(base.length + 1);
  return null;
}

function joinPath(dir: string, name: string) {
  return dir.endsWith("/") ? `${dir}${name}` : `${dir}/${name}`;
}

function Browser({
  connection,
  disabled,
  onRun,
}: {
  connection: RemoteConnection;
  disabled: boolean;
  onRun: (files: PlannedFile[], direction: TransferDirection) => Promise<void>;
}) {
  const [listing, setListing] = useState<RemoteListing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  const open = useCallback(
    async (dir: string | null) => {
      setLoading(true);
      try {
        setListing(await api.remoteBrowse(connection.id, dir));
        setError(null);
      } catch (e) {
        setError(errorText(e));
      } finally {
        setLoading(false);
      }
    },
    [connection.id],
  );
  useEffect(() => {
    open(null);
  }, [open]);

  async function transfer(direction: TransferDirection, paths: string[]) {
    try {
      const plan = await api.remotePlan(connection.id, direction, "all", false, paths);
      await onRun(plan.files, direction);
      if (direction === "upload" && listing) await open(listing.dir);
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function uploadHere() {
    if (!listing) return;
    const inside = relativeTo(listing.root, listing.dir);
    if (inside === null) return;
    const localRoot = await api.remoteLocalFolder(connection.id);
    const sep = localRoot.includes("\\") ? "\\" : "/";
    const start = inside ? `${localRoot}${sep}${inside.split("/").join(sep)}` : localRoot;
    const picked = await api.pickFiles("Pick files to upload", start);
    if (picked.length === 0) return;
    const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "");
    const base = norm(localRoot);
    const rel = picked.map((p) => {
      const n = norm(p);
      const same = sep === "\\" ? n.toLowerCase().startsWith(`${base.toLowerCase()}/`) : n.startsWith(`${base}/`);
      return same ? n.slice(base.length + 1) : null;
    });
    if (rel.some((r) => r === null)) {
      setError(`Pick files inside the site folder (${localRoot}); they go to the same place on the server.`);
      return;
    }
    await transfer("upload", rel as string[]);
  }

  if (!listing) {
    return error ? <p className="error small">{error}</p> : <p className="muted small">Opening the server…</p>;
  }
  const inside = relativeTo(listing.root, listing.dir);
  const parent = listing.dir === "/" ? null : listing.dir.replace(/\/[^/]+\/?$/, "") || "/";
  return (
    <div className="stack tight remote-browser">
      <div className="row between wrap centered">
        <div className="row wrap centered">
          <button type="button" className="btn small" disabled={!parent || loading} onClick={() => parent && open(parent)}>
            Up
          </button>
          <span className="mono small">{listing.dir}</span>
          {listing.dir !== listing.root && (
            <button type="button" className="link small" onClick={() => open(listing.root)}>
              Back to the site's folder
            </button>
          )}
        </div>
        {inside !== null && (
          <button type="button" className="btn small" disabled={disabled} onClick={uploadHere}>
            Upload files here…
          </button>
        )}
      </div>
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {inside === null && (
        <p className="muted small">This folder is outside the site's folder on the server, so files here can only be viewed.</p>
      )}
      <div className="grid-wrap">
        <table className="result-grid">
          <tbody>
            {listing.entries.length === 0 && (
              <tr>
                <td className="muted">This folder is empty.</td>
              </tr>
            )}
            {listing.entries.map((entry) => {
              const path = joinPath(listing.dir, entry.name);
              const rel = relativeTo(listing.root, path);
              return (
                <tr key={entry.name}>
                  <td>
                    {entry.dir ? (
                      <button type="button" className="link mono" onClick={() => open(path)}>
                        {entry.name}/
                      </button>
                    ) : (
                      entry.name
                    )}
                  </td>
                  <td className="num muted">{entry.dir ? "" : size(entry.size)}</td>
                  <td className="muted">{entry.modified ? new Date(entry.modified * 1000).toLocaleString() : ""}</td>
                  <td className="right">
                    {rel !== null && (
                      <button
                        type="button"
                        className="link small"
                        disabled={disabled}
                        onClick={() => transfer("download", [rel])}
                      >
                        Download
                      </button>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}

const CHANGE_LABEL: Record<string, string> = {
  added: "Added",
  modified: "Changed",
  deleted: "Deleted",
  renamed: "Renamed",
  new: "New",
  conflict: "Conflict",
};

function Git({ site }: { site: Site }) {
  const [status, setStatus] = useState<GitStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  const [url, setUrl] = useState("");
  const [relinking, setRelinking] = useState(false);
  const [message, setMessage] = useState("");
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [showAll, setShowAll] = useState(false);

  const act = useCallback(async (label: string | null, work: () => Promise<GitStatus>) => {
    setBusy(label);
    try {
      setStatus(await work());
      setError(null);
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setBusy(null);
    }
  }, []);

  useEffect(() => {
    act(null, () => api.gitStatus(site.domain));
  }, [act, site.domain]);

  async function link(e: FormEvent) {
    e.preventDefault();
    if (await act("Linking…", () => api.gitLink(site.domain, url))) {
      setRelinking(false);
      setUrl("");
    }
  }

  async function commit(e: FormEvent) {
    e.preventDefault();
    const identity = status?.identity ? [null, null] : [name, email];
    if (await act("Committing…", () => api.gitCommit(site.domain, message, identity[0], identity[1]))) setMessage("");
  }

  if (!status) return error ? <p className="error small">{error}</p> : <p className="muted small">Loading…</p>;
  if (!status.installed) {
    return (
      <p className="muted">
        Git isn't installed on this computer. Install it from <span className="mono">git-scm.com</span> (on Windows,
        "Git for Windows" with its default options), then come back here.
      </p>
    );
  }
  const errorLine = error && (
    <p className="error small" role="alert" style={{ whiteSpace: "pre-wrap" }}>
      {error}
    </p>
  );
  if (!status.repo || !status.remote || relinking) {
    return (
      <form className="stack" onSubmit={link}>
        <p className="muted small">
          Link this site to a repository on GitHub, GitLab, Bitbucket or any Git host. An empty site folder gets a copy
          of the repository; a folder that already has files keeps them, and anything that differs shows up as changes
          to commit.
        </p>
        <div className="field">
          <label htmlFor={`g-url-${site.domain}`}>Repository address</label>
          <input
            id={`g-url-${site.domain}`}
            className="mono"
            value={url}
            placeholder="https://github.com/you/app.git"
            required
            onChange={(e) => setUrl(e.target.value)}
          />
        </div>
        {errorLine}
        <div className="row">
          <button type="submit" className="btn primary" disabled={busy !== null}>
            {busy ?? "Link repository"}
          </button>
          {relinking && (
            <button type="button" className="btn ghost" onClick={() => setRelinking(false)}>
              Cancel
            </button>
          )}
        </div>
      </form>
    );
  }
  const changes = showAll ? status.changes : status.changes.slice(0, 10);
  const total = status.changes.length + status.more_changes;
  return (
    <div className="stack">
      <div className="row between wrap">
        <div className="stack tight">
          <span>
            <span className="strong">{status.branch ?? "No branch"}</span>
            <span className="muted"> · </span>
            <span className="mono small">{status.remote}</span>
          </span>
          <span className="muted small">
            {[
              status.ahead > 0 && `${plural(status.ahead, "commit")} to push`,
              status.behind > 0 && `${plural(status.behind, "commit")} to pull`,
              total > 0 ? `${plural(total, "changed file")}` : "No changes",
              !status.upstream && "not pushed yet",
            ]
              .filter(Boolean)
              .join(" · ")}
          </span>
          {status.root && <span className="muted small">Part of the repository in {status.root}</span>}
        </div>
        <div className="row wrap">
          <button type="button" className="btn small" disabled={busy !== null} onClick={() => act("Pulling…", () => api.gitPull(site.domain))}>
            {busy === "Pulling…" ? busy : "Pull"}
          </button>
          <button type="button" className="btn small primary" disabled={busy !== null} onClick={() => act("Pushing…", () => api.gitPush(site.domain))}>
            {busy === "Pushing…" ? busy : "Push"}
          </button>
          <button type="button" className="btn small ghost" disabled={busy !== null} onClick={() => act("Checking…", () => api.gitFetch(site.domain))}>
            {busy === "Checking…" ? busy : "Check the server"}
          </button>
          <button type="button" className="btn small ghost" onClick={() => setRelinking(true)}>
            Change address
          </button>
        </div>
      </div>
      {errorLine}
      {total > 0 && (
        <form className="stack" onSubmit={commit}>
          <div className="grid-wrap remote-files">
            <table className="result-grid">
              <tbody>
                {changes.map((c) => (
                  <tr key={c.path}>
                    <td className={c.kind === "conflict" ? "error" : "muted"}>{CHANGE_LABEL[c.kind]}</td>
                    <td>{c.path}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {total > changes.length && (
            <button type="button" className="link small" onClick={() => setShowAll(true)}>
              {status.changes.length > changes.length ? `Show all ${status.changes.length}` : `and ${status.more_changes} more`}
            </button>
          )}
          {!status.identity && (
            <div className="form-grid">
              <div className="field">
                <label htmlFor={`g-name-${site.domain}`}>Your name (for commits)</label>
                <input id={`g-name-${site.domain}`} value={name} required onChange={(e) => setName(e.target.value)} />
              </div>
              <div className="field">
                <label htmlFor={`g-email-${site.domain}`}>Your email</label>
                <input
                  id={`g-email-${site.domain}`}
                  type="email"
                  value={email}
                  required
                  onChange={(e) => setEmail(e.target.value)}
                />
              </div>
            </div>
          )}
          <div className="row folder-input">
            <input
              aria-label="What changed"
              className="grow"
              value={message}
              placeholder="What changed, e.g. New contact page"
              required
              onChange={(e) => setMessage(e.target.value)}
            />
            <button type="submit" className="btn" disabled={busy !== null}>
              {busy === "Committing…" ? busy : "Commit all changes"}
            </button>
          </div>
        </form>
      )}
    </div>
  );
}

type Scanning = Extract<RemoteProgress, { step: "scanning" }>;

/** Roughly how long is left, in words. */
function timeLeft(seconds: number): string {
  if (seconds < 60) return `about ${Math.max(5, Math.ceil(seconds / 5) * 5)} s left`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `about ${minutes} min left`;
  return `about ${Math.floor(minutes / 60)} h ${minutes % 60} min left`;
}

/**
 * The compare before a transfer: which side is being listed, files so far of
 * about how many (from the last compare, or the site folder's own count the
 * first time), a bar, the time left at the pace so far, and the folder now.
 */
function Comparing({ progress }: { progress: Scanning | null }) {
  // When this side started, to work out the pace.
  const start = useRef<{ side: Scanning["side"]; at: number; found: number } | null>(null);
  if (progress && start.current?.side !== progress.side) {
    start.current = { side: progress.side, at: Date.now(), found: progress.found };
  }
  if (!progress) {
    return (
      <div className="progress-line remote-compare">
        <div className="progress" role="progressbar" aria-label="Comparing files">
          <div className="progress-fill busy" style={{ width: "30%" }} />
        </div>
        <span className="muted small" role="status">Connecting…</span>
      </div>
    );
  }
  const { side, folder, found, expected } = progress;
  const total = expected ? Math.max(expected, found) : null;
  const percent = total ? Math.min(99, Math.floor((found * 100) / total)) : null;
  let eta: string | null = null;
  if (total && start.current && total > found) {
    const seconds = (Date.now() - start.current.at) / 1000;
    const done = found - start.current.found;
    if (seconds >= 2 && done > 0) eta = timeLeft(((total - found) * seconds) / done);
  }
  const count = total
    ? `${found.toLocaleString()} of about ${total.toLocaleString()} files`
    : `${found.toLocaleString()} ${found === 1 ? "file" : "files"} so far`;
  return (
    <div className="progress-line remote-compare">
      <span className="small">{side === "local" ? "Reading the site folder…" : "Listing files on the server…"}</span>
      <div
        className="progress"
        role="progressbar"
        aria-label="Comparing files"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent ?? undefined}
      >
        <div className={percent === null ? "progress-fill busy" : "progress-fill"} style={{ width: `${percent ?? 30}%` }} />
      </div>
      <span className="muted small" role="status">
        {count}
        {percent !== null && <span className="mono"> · {percent}%</span>}
        {eta && ` · ${eta}`}
      </span>
      <span className="mono muted small remote-compare-path" title={folder || "/"}>
        {folder || "/"}
      </span>
    </div>
  );
}
