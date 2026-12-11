import { useEffect, useState, type FormEvent } from "react";
import { api, errorText, type RemoteConnection, type Site } from "../../lib/api";
import { useT } from "../../lib/i18n";
import { useBusy } from "../../lib/tabLife";
import { wp, type WpInstalled, type WpInstallPreview } from "../../lib/wordpress";
import { Progress, useSyncProgress } from "./Live";
import { size } from "./WordPressTools";

/** A kind of file in the preview, in words. */
function groupName(t: ReturnType<typeof useT>, name: WpInstallPreview["groups"][number]["name"]) {
  switch (name) {
    case "core":
      return t("WordPress itself");
    case "plugins":
      return t("Plugins");
    case "themes":
      return t("Themes");
    case "media":
      return t("Media");
    default:
      return t("Other files");
  }
}

/** The host's name in an address, e.g. `example.com`. */
function hostOf(url: string) {
  const m = /^https?:\/\/([^/?#\s]+)/i.exec(url.trim());
  return m ? m[1] : "";
}

/**
 * The Live site part of a WordPress site that isn't a copy of one yet: puts
 * it on a host through one of its servers, into a WordPress already there.
 * Afterwards it is a copy of the host's site, to push and pull.
 */
export function InstallOnHost({ site, onInstalled }: { site: Site; onInstalled: () => void }) {
  const t = useT();
  const [servers, setServers] = useState<RemoteConnection[] | null>(null);
  const [server, setServer] = useState("");
  const [url, setUrl] = useState("");
  const [confirm, setConfirm] = useState("");
  const [running, setRunning] = useState(false);
  useBusy(running);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<WpInstalled | null>(null);
  const [progress, setProgress] = useSyncProgress(site.domain);
  // Set once a run started and failed: running it again sends only what is missing.
  const [tried, setTried] = useState(false);
  const [preview, setPreview] = useState<WpInstallPreview | null>(null);
  const [ignored, setIgnored] = useState<string[]>([]);
  const host = hostOf(url);
  const chosen = servers?.find((c) => c.id === server);

  useEffect(() => {
    api
      .remoteConnections(site.domain)
      .then((d) => {
        setServers(d.connections);
        if (d.connections.length) setServer(d.connections[0].id);
      })
      .catch((e) => setError(errorText(e)));
  }, [site.domain]);

  // A plugin connection's host is the site's address: start from it.
  useEffect(() => {
    if (chosen?.protocol === "plugin" && /^https?:\/\//i.test(chosen.host)) setUrl(chosen.host);
  }, [chosen?.id, chosen?.protocol, chosen?.host]);

  useEffect(() => {
    wp.installPreview(site.domain)
      .then(setPreview)
      .catch(() => setPreview(null));
  }, [site.domain, ignored]);

  /** Adds a folder to the site's ignore list, so it is never sent. */
  async function neverUpload(path: string) {
    try {
      const lists = await api.uploadIgnore(site.domain);
      if (!lists.site.includes(path)) await api.setSiteUploadIgnore(site.domain, [...lists.site, path]);
      setIgnored((list) => [...list, path]);
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function install(e?: FormEvent) {
    e?.preventDefault();
    setRunning(true);
    setError(null);
    setProgress(null);
    try {
      setDone(await wp.install(site.domain, server, url.trim(), confirm.trim()));
    } catch (err) {
      setError(errorText(err));
      setTried(true);
    } finally {
      setRunning(false);
    }
  }

  if (done) {
    return (
      <div className="stack">
        <p className="notice small">
          {t("{domain} is on {url}. {count} files were sent; the host's database was backed up first.", {
            domain: site.domain,
            url: url.trim(),
            count: done.files,
          })}
        </p>
        {done.notes.map((n) => (
          <p key={n} className="muted small">
            {n}
          </p>
        ))}
        <div className="row">
          <button type="button" className="btn primary" onClick={onInstalled}>
            {t("Open Live site")}
          </button>
        </div>
      </div>
    );
  }

  return (
    <form className="stack form" onSubmit={install}>
      <p className="muted small">
        {t(
          "This site isn't linked to a live site yet. Put it on a host: Stackyard uploads every file and the database into a WordPress already installed there, with every address changed to the host's. After that, push and pull work as for a cloned site.",
        )}
      </p>
      {servers && servers.length === 0 ? (
        <p className="notice small">
          {t(
            "Add the host under Servers first: SFTP, FTP, or the Stackyard Connect plugin with a code that allows changes.",
          )}
        </p>
      ) : (
        <>
          <div className="form-grid">
            <div className="field">
              <label htmlFor={`in-server-${site.domain}`}>{t("Server")}</label>
              <select id={`in-server-${site.domain}`} value={server} onChange={(e) => setServer(e.target.value)}>
                {(servers ?? []).map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name} · {c.host}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor={`in-url-${site.domain}`}>{t("Live site's address")}</label>
              <input
                id={`in-url-${site.domain}`}
                className="mono"
                value={url}
                placeholder="https://example.com"
                onChange={(e) => setUrl(e.target.value)}
              />
            </div>
          </div>
          {preview && preview.files > 0 && (
            <div className="stack tight">
              <p className="muted small">
                {t("Up to {count} files ({size}) are sent; files the host already has as they are here are left out.", {
                  count: preview.files.toLocaleString(),
                  size: size(preview.bytes),
                })}
              </p>
              <ul className="muted small plain-list">
                {preview.groups
                  .filter((g) => g.files > 0)
                  .map((g) => (
                    <li key={g.name}>
                      {groupName(t, g.name)}: {g.files.toLocaleString()} · {size(g.bytes)}
                    </li>
                  ))}
              </ul>
              {preview.outside.length > 0 && (
                <div className="stack tight">
                  <p className="small">
                    {t("These aren't part of WordPress and would go to the host too. Keep them here?")}
                  </p>
                  {preview.outside.map((o) => (
                    <div key={o.path} className="row small">
                      <span className="mono grow">
                        {o.path} · {o.files.toLocaleString()} · {size(o.bytes)}
                      </span>
                      <button type="button" className="btn small" onClick={() => void neverUpload(o.path)}>
                        {t("Never upload this")}
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
          {host && (
            <div className="field">
              <label htmlFor={`in-confirm-${site.domain}`}>
                {t("Type {host} to confirm: the site there is replaced", { host })}
              </label>
              <input
                id={`in-confirm-${site.domain}`}
                className="mono"
                value={confirm}
                autoComplete="off"
                onChange={(e) => setConfirm(e.target.value)}
              />
            </div>
          )}
          {running ? (
            <Progress progress={progress} onStop={() => void wp.syncStop()} />
          ) : (
            <div className="row">
              <button type="submit" className="btn danger" disabled={!server || !host || confirm.trim() !== host}>
                {tried ? t("Continue") : t("Put it on the host")}
              </button>
            </div>
          )}
        </>
      )}
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {error && tried && (
        <p className="muted small">
          {t("Continue sends only what is still missing: files already on the host as they are here are left out.")}
        </p>
      )}
    </form>
  );
}
