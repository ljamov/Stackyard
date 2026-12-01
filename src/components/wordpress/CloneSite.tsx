import { useEffect, useRef, useState, type FormEvent } from "react";
import { api, errorText, type Site } from "../../lib/api";
import { useT } from "../../lib/i18n";
import {
  wp,
  type WpCloneProgress,
  type WpCloneSpace,
  type WpCloneSource,
  type WpFound,
  type WpMedia,
  type WpProtocol,
  type WpRoute,
  type WpSavedConnection,
  type WpSizes,
} from "../../lib/wordpress";
import { size } from "./WordPressTools";
import { closeClone, editClone, minimizeClone, pauseClone, retryClone, startClone, stopClone, useClones } from "../../lib/clones";
import { CloneProgress, StepProgress } from "./Clones";
import { duration } from "./SyncSteps";
import { ConnectionCheck } from "../ConnectionCheck";
import { useBusy } from "../../lib/tabLife";
import { FileTree } from "./FileTree";
import { useProActive } from "../../lib/licence";
import { ProBadge } from "../ProSlot";

type T = ReturnType<typeof useT>;
type From = "saved" | "new" | "files" | "code";

/** The core's errors end with this when it needs the live site's address typed in. */
const NEED_ADDRESS = "Type it in the Live site's address box";

/** The site this name would take, e.g. `shop` → `shop.stack` (stagings have more dots). */
function takenBy(sites: Site[], name: string) {
  return sites.find((s) => s.domain.startsWith(`${name}.`) && s.domain.split(".").length === 2);
}

/** `shop` → `shop-2`, or the next number no site uses. */
function freeName(sites: Site[], name: string) {
  const base = name.replace(/-\d+$/, "");
  for (let n = 2; ; n++) if (!takenBy(sites, `${base}-${n}`)) return `${base}-${n}`;
}

/** `https://www.shop.example/` → `shop`. */
function nameFrom(url: string) {
  const host = url.replace(/^[a-z]+:\/\//i, "").split(/[/:]/)[0].replace(/^www\./, "");
  return (host.split(".")[0] || "")
    .toLowerCase()
    .replace(/[^a-z0-9-]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

function routeText(t: T, route: WpRoute | null) {
  if (route === "ssh") return t("SSH: files over SFTP, database exported on the server");
  if (route === "helper") return t("Files over SFTP or FTP, database through Stackyard's helper");
  return t("Backup files from this computer");
}

/** Why Look for WordPress can't be pressed yet. */
function notReadyText(t: T, from: From) {
  if (from === "files") return t("Pick the backup files first.");
  if (from === "code") return t("Paste the connection code first; it starts with stackyard-connect:");
  if (from === "saved") return t("Pick a saved server first.");
  return t("Type the server address and user name first.");
}

/** What Look for WordPress is waiting on, in words, under its bar. */
function lookingText(t: T, from: From, p: WpCloneProgress | null) {
  if (from === "files") {
    if (p?.message.startsWith("Unpacking"))
      return t("Unpacking reads the whole backup once; a few GB take some minutes. The clone after uses what is unpacked here, so it doesn't unpack it again.");
    return t("Reading the unpacked backup; this takes a moment.");
  }
  if (from === "code") return t("Asking the Stackyard Connect plugin on the live site about the site.");
  return t("Logging in to the server and reading WordPress there; this takes up to a minute.");
}

export function stageText(t: T, stage: WpCloneProgress["stage"]) {
  return {
    connecting: t("Connecting"),
    files: t("Files"),
    database: t("Database"),
    loading: t("Loading"),
    finishing: t("Finishing"),
  }[stage];
}

/** How much the live site's files hold: WordPress core, themes, plugins, media and all of them. */
function FileSizes({ sizes }: { sizes: WpSizes }) {
  const t = useT();
  const n = (count: number) => count.toLocaleString();
  const all = ["core", "themes", "plugins", "uploads", "other"] as const;
  const total = all.reduce((sum, k) => ({ files: sum.files + sizes[k].files, bytes: sum.bytes + sizes[k].bytes }), { files: 0, bytes: 0 });
  const more = sizes.complete ? "" : `${t("at least")} `;
  const rows: [string, string][] = [
    [t("WordPress core"), `${t("{count} files", { count: n(sizes.core.files) })} · ${size(sizes.core.bytes)}`],
    [t("Themes"), `${t("{count} themes", { count: n(sizes.themes.items) })} · ${size(sizes.themes.bytes)}`],
    [t("Plugins"), `${t("{count} plugins", { count: n(sizes.plugins.items) })} · ${size(sizes.plugins.bytes)}`],
    [t("Media (uploads)"), `${t("{count} files", { count: n(sizes.uploads.files) })} · ${size(sizes.uploads.bytes)}`],
  ];
  if (sizes.other.files > 0) rows.push([t("Other files"), `${t("{count} files", { count: n(sizes.other.files) })} · ${size(sizes.other.bytes)}`]);
  return (
    <>
      {rows.map(([label, value]) => (
        <div key={label} className="list-row">
          <dt className="muted small">{label}</dt>
          <dd className="small">
            {more}
            {value}
          </dd>
        </div>
      ))}
      <div className="list-row">
        <dt className="small">{t("All files")}</dt>
        <dd className="small">
          <strong>
            {more}
            {t("{count} files", { count: n(total.files) })} · {size(total.bytes)}
          </strong>
          {sizes.skipped.files > 0 && (
            <span className="muted">
              {" "}
              · {t("{size} of caches and backups inside the site are left out", { size: size(sizes.skipped.bytes) })}
            </span>
          )}
        </dd>
      </div>
      {!!sizes.items?.length && (
        <div className="list-row">
          <dt className="muted small">{t("What is copied")}</dt>
          <dd className="small">
            <details>
              <summary>{t("{count} themes and plugins, biggest first", { count: sizes.items.length })}</summary>
              <ul className="clone-items">
                {sizes.items.map((item) => (
                  <li key={`${item.kind}:${item.slug}`}>
                    <span className="mono">{item.slug}</span> <span className="muted">{item.kind === "theme" ? t("theme") : t("plugin")}</span>{" "}
                    <span className="mono muted">{size(item.bytes)}</span>
                  </li>
                ))}
              </ul>
            </details>
          </dd>
        </div>
      )}
    </>
  );
}

/** Bytes a clone needs on the site's drive and on the drive with Stackyard's data. */
function spaceNeeded(from: From, found: WpFound, media: WpMedia, leftOut = 0) {
  const sizes = found.files;
  const all = sizes ? Math.max(0, sizes.core.bytes + sizes.themes.bytes + sizes.plugins.bytes + sizes.uploads.bytes + sizes.other.bytes - leftOut) : 0;
  const files = from !== "files" && from !== "code" && media === "from-live" && sizes ? all - sizes.uploads.bytes : all;
  const db = found.database_bytes;
  // The plugin's export (files and database in one .tar) is downloaded and
  // kept until it is unpacked beside the sites; the files then move into place.
  if (from === "code") return { site: files, data: files + db * 2 };
  // The database export, then the database itself.
  return { site: files, data: db * 2 };
}

/** Whether the copy fits, said before it starts. */
function SpaceCheck({ need, space, override, onOverride }: { need: { site: number; data: number }; space: WpCloneSpace; override: boolean; onOverride: (on: boolean) => void }) {
  const t = useT();
  const drives = space.same_drive
    ? [{ need: need.site + need.data, free: space.site_free, where: space.site_folder }]
    : [
        { need: need.site, free: space.site_free, where: space.site_folder },
        { need: need.data, free: space.data_free, where: space.data_folder },
      ];
  const short = drives.filter((d) => d.free !== null && d.free < d.need * 1.1);
  return (
    <>
      <div className="list-row">
        <dt className="muted small">{t("Space needed")}</dt>
        <dd className="small">
          {drives.map((d) => (
            <div key={d.where} className={d.free !== null && d.free < d.need * 1.1 ? "warn" : undefined}>
              {d.free === null
                ? t("about {need} on the drive with {folder}", { need: size(d.need), folder: d.where })
                : t("about {need} on the drive with {folder} ({free} free)", { need: size(d.need), folder: d.where, free: size(d.free) })}
            </div>
          ))}
        </dd>
      </div>
      {short.length > 0 && (
        <div className="notice small stack tight" role="alert">
          <span>
            {t("This copy may not fit: the drive with {folder} has {free} free and the clone needs about {need}. Free up space there, or pick a site folder on a drive with more room (Settings › folder for new sites).", {
              folder: short[0].where,
              free: size(short[0].free ?? 0),
              need: size(short[0].need),
            })}
          </span>
          <label className="row centered">
            <input type="checkbox" checked={override} onChange={(e) => onOverride(e.target.checked)} />
            {t("Clone anyway")}
          </label>
        </div>
      )}
    </>
  );
}

function spaceShort(need: { site: number; data: number }, space: WpCloneSpace | null) {
  if (!space) return false;
  const tight = (n: number, free: number | null) => free !== null && free < n * 1.1;
  return space.same_drive ? tight(need.site + need.data, space.site_free) : tight(need.site, space.site_free) || tight(need.data, space.data_free);
}

/** New site › Clone from a live server: find WordPress, choose, clone. Each form is one clone of many. */
export function CloneSite({ id, onCloned }: { id: string; onCloned: (domain: string) => void }) {
  const t = useT();
  const job = useClones().find((c) => c.id === id);
  // Without an active Pro licence only backup files can be made into a site.
  const proLive = useProActive("wordpress-live");
  const [from, setFrom] = useState<From>(job?.dropped?.length || !proLive ? "files" : "new");
  useEffect(() => {
    if (!proLive) setFrom("files");
  }, [proLive]);
  const [saved, setSaved] = useState<WpSavedConnection[]>([]);
  const [savedId, setSavedId] = useState("");
  const [protocol, setProtocol] = useState<WpProtocol>("sftp");
  const [host, setHost] = useState("");
  const [port, setPort] = useState("");
  const [user, setUser] = useState("");
  const [password, setPassword] = useState("");
  const [keyFile, setKeyFile] = useState("");
  const [remoteDir, setRemoteDir] = useState("");
  const [files, setFiles] = useState<string[]>(job?.dropped ?? []);
  const [code, setCode] = useState("");
  const [url, setUrl] = useState("");
  const [found, setFound] = useState<WpFound | null>(null);
  const [root, setRoot] = useState("");
  const [name, setName] = useState("");
  const [media, setMedia] = useState<WpMedia>("download");
  // Folders and files unticked in the tree (code clones), and how much they hold.
  const [skip, setSkip] = useState<string[]>([]);
  const [leftOut, setLeftOut] = useState(0);
  const [busy, setBusy] = useState<string | null>(null);
  useBusy(busy !== null);
  // Where Look for WordPress is: unpacking backup files says how far.
  const [looking, setLooking] = useState<WpCloneProgress | null>(null);
  const fromImport = job?.place === "import";
  const [error, setError] = useState<string | null>(null);
  const [unfinished, setUnfinished] = useState(false);
  const [sites, setSites] = useState<Site[]>([]);
  // An imported backup is usually meant to take the old copy's place.
  const [replace, setReplace] = useState(from === "files");
  const [space, setSpace] = useState<WpCloneSpace | null>(null);
  const [spaceOverride, setSpaceOverride] = useState(false);
  const urlInput = useRef<HTMLInputElement>(null);
  const needsAddress = !!error?.includes(NEED_ADDRESS);
  const existing = name ? takenBy(sites, name) : undefined;

  useEffect(() => {
    api
      .listSites()
      .then(setSites)
      .catch(() => setSites([]));
  }, []);
  useEffect(() => setReplace(from === "files"), [name, from]);
  useEffect(() => {
    if (!found || !name) return;
    wp.cloneSpace(name, null)
      .then(setSpace)
      .catch(() => setSpace(null));
  }, [found, name]);
  useEffect(() => {
    if (needsAddress) urlInput.current?.focus();
  }, [needsAddress]);

  useEffect(() => {
    wp.savedConnections()
      .then((list) => {
        setSaved(list);
        if (list.length) setSavedId(list[0].id);
      })
      .catch(() => setSaved([]));
  }, []);
  useEffect(() => {
    if (!name) return;
    wp.cloneUnfinished(name)
      .then(setUnfinished)
      .catch(() => setUnfinished(false));
  }, [name, error]);

  function source(): WpCloneSource {
    if (from === "saved") return { kind: "saved", id: savedId };
    if (from === "files") return { kind: "files", files };
    if (from === "code") return { kind: "code", code: code.trim() };
    return {
      kind: "new",
      connection: {
        site: "",
        name: "Live",
        protocol,
        host: host.trim(),
        port: port.trim() ? Number(port) : null,
        user: user.trim(),
        password: password || null,
        key_file: keyFile.trim() || null,
        remote_dir: remoteDir.trim(),
      },
    };
  }

  useEffect(() => {
    const off = wp.onInspectProgress((p) => {
      if (p.job === id) setLooking(p);
    });
    return () => void off.then((f) => f());
  }, [id]);

  // A backup from Import backup is looked at at once.
  const started = useRef(false);
  useEffect(() => {
    if (started.current || !fromImport || !files.length || found) return;
    started.current = true;
    void inspect();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function look(e: FormEvent) {
    e.preventDefault();
    void inspect();
  }

  async function inspect() {
    setBusy(t("Looking for WordPress…"));
    setLooking(null);
    setError(null);
    setFound(null);
    setSkip([]);
    setLeftOut(0);
    try {
      const result = await wp.cloneInspect(id, source(), root || null, url.trim() || null);
      setFound(result);
      setRoot(result.root);
      if (result.url && !url) setUrl(result.url);
      if (!name) setName(nameFrom(result.url || url));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
      setLooking(null);
    }
  }

  function cancel() {
    // What was unpacked of the backup goes too; the clone would have used it.
    if (from === "files" && files.length) void wp.backupForget(files);
    closeClone(id);
  }

  function clone() {
    setError(null);
    const live = url.trim() || found?.url || "";
    const label =
      live.replace(/^[a-z]+:\/\//i, "").replace(/\/$/, "") ||
      (from === "code" ? t("connection code") : from === "files" ? files.map((f) => f.split(/[\\/]/).pop()).join(", ") : host.trim() || saved.find((c) => c.id === savedId)?.host || "");
    void startClone(
      id,
      source(),
      { name, folder: null, root: root || null, url: url.trim() || null, media, https: true, replace: !!existing && replace, skip: from === "code" ? skip : [] },
      label,
    );
  }

  async function pickFiles() {
    const picked = await api.pickFiles(t("Pick the backup files (archives and .sql)"), undefined, true);
    if (picked.length) {
      setFiles(picked);
      setFound(null);
    }
  }

  async function pickKey() {
    const [picked] = await api.pickFiles(t("Pick the private key"), undefined, false);
    if (picked) setKeyFile(picked);
  }

  if (job && job.state !== "new") return <CloneJob id={id} onCloned={onCloned} />;

  const ready =
    from === "code" ? code.trim().startsWith("stackyard-connect:") : from === "files" ? files.length > 0 : from === "saved" ? !!savedId : !!host.trim() && !!user.trim();
  return (
    <section className="card stack" aria-labelledby={`${id}-h`}>
      <div className="row between centered">
        <h2 id={`${id}-h`}>
          {fromImport ? t("Import {file}", { file: files.map((f) => f.split(/[\\/]/).pop()).join(", ") }) : t("Clone from a live server")}
        </h2>
        <button type="button" className="btn ghost" onClick={cancel} disabled={busy !== null}>
          {t("Cancel")}
        </button>
      </div>
      <p className="muted small">
        {fromImport
          ? t("Stackyard unpacks the backup, finds WordPress and its database in it, and makes a local site with every live address changed to the local one.")
          : t(
              "Copies a live WordPress or WooCommerce site to this computer: files, database and settings, with every live address changed to the local one. Nothing on the live site is changed.",
            )}
      </p>
      <form className="stack form" onSubmit={look}>
        {!fromImport && (
        <div className="row wrap" role="radiogroup" aria-label={t("Where is the live site?")}>
          {saved.length > 0 && (
            <label className="row centered small">
              <input type="radio" checked={from === "saved"} disabled={!proLive} onChange={() => setFrom("saved")} />
              {t("A saved server")}
            {!proLive && <ProBadge />}
            </label>
          )}
          <label className="row centered small">
            <input type="radio" checked={from === "new"} disabled={!proLive} onChange={() => setFrom("new")} />
            {t("A server (SFTP or FTP)")}
            {!proLive && <ProBadge />}
          </label>
          <label className="row centered small">
            <input type="radio" checked={from === "files"} onChange={() => setFrom("files")} />
            {t("Backup files")}
          </label>
          <label className="row centered small">
            <input type="radio" checked={from === "code"} disabled={!proLive} onChange={() => setFrom("code")} />
            {t("A connection code (no FTP)")}
            {!proLive && <ProBadge />}
          </label>
        </div>
        )}

        {from === "code" && (
          <div className="field">
            <label htmlFor="cl-code">{t("Connection code")}</label>
            <textarea
              id="cl-code"
              className="mono"
              rows={3}
              value={code}
              placeholder="stackyard-connect:…"
              spellCheck={false}
              onChange={(e) => {
                setCode(e.target.value);
                setFound(null);
              }}
            />
            <span className="muted small">
              {t(
                "For a site whose FTP login you don't have. Install the Stackyard Connect plugin on it, open Tools › Stackyard Connect there, make a connection code and paste it here. The site then exports itself and Stackyard downloads it.",
              )}
            </span>
          </div>
        )}

        {from === "saved" && (
          <div className="field">
            <label htmlFor="cl-saved">{t("Server")}</label>
            <select id="cl-saved" value={savedId} onChange={(e) => setSavedId(e.target.value)}>
              {saved.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name} · {c.user}@{c.host} ({c.site})
                </option>
              ))}
            </select>
          </div>
        )}

        {from === "new" && (
          <div className="server-grid">
            <div className="row-wide">
              <div className="field">
                <label htmlFor="cl-protocol">{t("Connect with")}</label>
                <select id="cl-protocol" value={protocol} onChange={(e) => setProtocol(e.target.value as WpProtocol)}>
                  <option value="sftp">{t("SFTP (SSH)")}</option>
                  <option value="ftps">FTPS</option>
                  <option value="ftp">FTP</option>
                </select>
              </div>
              <div className="field">
                <label htmlFor="cl-host">{t("Server address")}</label>
                <input id="cl-host" className="mono" value={host} placeholder="203.0.113.10" onChange={(e) => setHost(e.target.value)} />
              </div>
              <div className="field">
                <label htmlFor="cl-port">{t("Port")}</label>
                <input
                  id="cl-port"
                  className="mono"
                  inputMode="numeric"
                  value={port}
                  placeholder={protocol === "sftp" ? "22" : "21"}
                  onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))}
                />
              </div>
            </div>
            <div className="row-half">
              <div className="field">
                <label htmlFor="cl-user">{t("User name")}</label>
                <input id="cl-user" className="mono" value={user} onChange={(e) => setUser(e.target.value)} />
              </div>
              <div className="field">
                <label htmlFor="cl-password">{keyFile ? t("Key passphrase") : t("Password")}</label>
                <input id="cl-password" type="password" value={password} onChange={(e) => setPassword(e.target.value)} />
              </div>
            </div>
            <div className="row-half">
              <div className="field">
                <label htmlFor="cl-dir">{t("Folder on the server (optional)")}</label>
                <input id="cl-dir" className="mono" value={remoteDir} placeholder="/home/user/public_html" onChange={(e) => setRemoteDir(e.target.value)} />
                <span className="muted small">{t("Stackyard looks for WordPress in it and the folders below.")}</span>
              </div>
              {protocol === "sftp" && (
                <div className="field">
                  <label htmlFor="cl-key">{t("Private key (optional)")}</label>
                  <div className="row folder-input">
                    <input id="cl-key" className="mono grow" value={keyFile} onChange={(e) => setKeyFile(e.target.value)} />
                    <button type="button" className="btn" onClick={pickKey}>
                      {t("Browse…")}
                    </button>
                  </div>
                </div>
              )}
            </div>
            <p className="muted small">
              {t("The new site keeps this login under Manage › Servers & Git as Live, for live pull and push; change it there any time. Cloning again from the same server updates it instead of adding another.")}
            </p>
          </div>
        )}

        {from === "files" && !fromImport && (
          <div className="stack">
            <div className="row">
              <button type="button" className="btn" onClick={pickFiles}>
                {t("Pick backup files…")}
              </button>
              {files.length > 0 && <span className="mono small muted">{files.map((f) => f.split(/[\\/]/).pop()).join(", ")}</span>}
            </div>
            <span className="muted small">
              {t(
                "A full backup from the hosting panel (cPanel, Plesk, DirectAdmin) or a zip of the site's files, plus the database export (.sql or .sql.gz) if it is separate.",
              )}{" "}
              {t(
                "An export from the Stackyard Connect plugin (Tools › Stackyard Connect in the site's admin) is one file with both. You can also drop it on the Sites screen.",
              )}
            </span>
          </div>
        )}

        {from !== "files" && from !== "code" && (
          <div className="field">
            <label htmlFor="cl-url">{t("Live site's address")}</label>
            <input
              id="cl-url"
              ref={urlInput}
              className="mono"
              value={url}
              placeholder="https://example.com"
              aria-describedby={needsAddress ? "cl-url-why" : undefined}
              onChange={(e) => setUrl(e.target.value)}
            />
            {needsAddress ? (
              <div id="cl-url-why" className="notice small stack">
                <span>{t("Stackyard found the server, but needs the live site's address to read its database. Type it above, e.g. https://example.com, and press Look for WordPress again.")}</span>
                <span className="muted">{error}</span>
              </div>
            ) : (
              <span className="muted small">
                {t("Needed only when the server has no SSH: the database then comes through the site's own address.")}
              </span>
            )}
          </div>
        )}

        <div className="row centered">
          <button type="submit" className="btn" disabled={!ready || busy !== null} aria-describedby={`${id}-why`}>
            {busy === t("Looking for WordPress…") ? busy : found ? t("Look again") : t("Look for WordPress")}
          </button>
          {busy !== null && from === "files" && (
            <button type="button" className="btn ghost" onClick={() => void wp.cloneInspectStop(id)}>
              {t("Stop")}
            </button>
          )}
        </div>
        {busy !== null ? (
          <StepProgress progress={looking} label={t("Looking for WordPress")} />
        ) : (
          !ready && (
            <p id={`${id}-why`} className="muted small">
              {notReadyText(t, from)}
            </p>
          )
        )}
        {busy !== null && <p className="muted small">{lookingText(t, from, looking)}</p>}
      </form>

      {found && (
        <div className="stack">
          <dl className="facts">
            {!found.root ? null : found.roots.length > 1 ? (
              <div className="list-row">
                <dt className="muted small">{t("WordPress folder")}</dt>
                <dd className="small">
                  <select value={root} onChange={(e) => setRoot(e.target.value)} aria-label={t("WordPress folder")}>
                    {found.roots.map((r) => (
                      <option key={r} value={r}>
                        {r}
                      </option>
                    ))}
                  </select>
                </dd>
              </div>
            ) : (
              <div className="list-row">
                <dt className="muted small">{t("WordPress folder")}</dt>
                <dd className="small mono">{found.root}</dd>
              </div>
            )}
            {found.url && (
              <div className="list-row">
                <dt className="muted small">{t("Address")}</dt>
                <dd className="small mono">{found.url}</dd>
              </div>
            )}
            <div className="list-row">
              <dt className="muted small">{t("Versions")}</dt>
              <dd className="small">
                {[found.wordpress && `WordPress ${found.wordpress}`, found.php && `PHP ${found.php}`, found.mysql]
                  .filter(Boolean)
                  .join(" · ") || t("unknown")}
              </dd>
            </div>
            <div className="list-row">
              <dt className="muted small">{t("Database")}</dt>
              <dd className="small">
                {found.tables > 0 ? `${t("{count} tables", { count: found.tables })} · ` : ""}
                {size(found.database_bytes)}
              </dd>
            </div>
            {found.files && <FileSizes sizes={found.files} />}
            {space && name && <SpaceCheck need={spaceNeeded(from, found, media, from === "code" ? leftOut : 0)} space={space} override={spaceOverride} onOverride={setSpaceOverride} />}
            <div className="list-row">
              <dt className="muted small">{t("How")}</dt>
              <dd className="small">
                {from === "code" ? t("Through the Stackyard Connect plugin on the live site") : routeText(t, found.route)}
              </dd>
            </div>
          </dl>
          {from === "code" && (
            <details className="clone-pick">
              <summary className="small">
                {t("Choose folders and files")}
                {skip.length > 0 && <span className="muted"> · {t("{count} left out", { count: skip.length })}</span>}
              </summary>
              <p className="muted small">
                {t(
                  "Untick what the live server can't send in one go, such as big videos, and copy it into the site's folder by hand later. Pull and push leave those alone. The export comes down in pieces of at most 100 MB, so hosts that refuse big downloads (error 413) work too.",
                )}
              </p>
              <FileTree code={code.trim()} skip={skip} onSkip={setSkip} onLeftOutBytes={setLeftOut} />
            </details>
          )}
          {found.files && !found.files.complete && (
            <p className="muted small">{t("Counting the files on the server took too long, so the sizes above are what was counted before it stopped.")}</p>
          )}
          {found.notes.map((n) => (
            <p key={n} className="muted small">
              {n}
            </p>
          ))}
          <div className="form-grid">
            <div className="field">
              <label htmlFor="cl-name">{t("Name")}</label>
              <div className="input-affix">
                <input
                  id="cl-name"
                  className="mono"
                  value={name}
                  onChange={(e) => setName(e.target.value.toLowerCase().replace(/[^a-z0-9-]/g, "-"))}
                  required
                />
                <span className="mono muted">.stack</span>
              </div>
            </div>
            {from !== "files" && from !== "code" && (
              <div className="field">
                <span className="small">{t("Media (wp-content/uploads)")}</span>
                <label className="row centered small">
                  <input type="radio" checked={media === "download"} onChange={() => setMedia("download")} />
                  {t("Download it all")}
                  {found.files ? ` (${size(found.files.uploads.bytes)})` : ""}
                </label>
                <label className="row centered small">
                  <input type="radio" checked={media === "from-live"} onChange={() => setMedia("from-live")} />
                  {t("Leave it on the live site; load each file when a page needs it")}
                </label>
              </div>
            )}
          </div>
          {existing && !unfinished && (
            <div className="notice small stack">
              <span>{t("A site named {domain} already exists.", { domain: existing.domain })}</span>
              <label className="row centered">
                <input type="checkbox" checked={replace} onChange={(e) => setReplace(e.target.checked)} />
                {t("Replace it with the copy. Stackyard backs it up first (files and database), so you can restore it under Manage › Backups.")}
              </label>
              <div className="row">
                <button type="button" className="btn" onClick={() => setName(freeName(sites, name))}>
                  {t("Use {name} instead", { name: freeName(sites, name) })}
                </button>
              </div>
            </div>
          )}
          {unfinished && !busy && (
            <p className="notice small">{t("An earlier clone with this name stopped halfway; cloning again continues where it stopped.")}</p>
          )}
          <div className="row">
            <button
              type="button"
              className={`btn ${existing && replace ? "danger" : "primary"}`}
              disabled={!name || busy !== null || (!!existing && !unfinished && !replace) || (!spaceOverride && spaceShort(spaceNeeded(from, found, media, from === "code" ? leftOut : 0), space))}
              onClick={clone}
            >
              {unfinished ? t("Continue the clone") : existing && replace ? t("Replace and clone") : t("Clone")}
            </button>
          </div>
        </div>
      )}
      {error && !needsAddress && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {error && !needsAddress && from !== "files" && from !== "code" && <ConnectionCheck run={() => wp.cloneCheck(source())} />}
    </section>
  );
}

/** A clone that was started: how far it is, then the new site or what went wrong. */
function CloneJob({ id, onCloned }: { id: string; onCloned: (domain: string) => void }) {
  const t = useT();
  const job = useClones().find((c) => c.id === id);
  if (!job) return null;
  const domain = job.result ? `${job.result.site.name}${job.result.site.tld}` : `${job.name}.stack`;
  const minimize = (
    <button type="button" className="btn ghost" onClick={() => minimizeClone(id)} title={t("Keeps cloning; the status bar shows every clone")}>
      {t("Minimize")}
    </button>
  );

  if (job.state === "done" && job.result) {
    const cloned = job.result;
    return (
      <section className="card stack" aria-labelledby={`${id}-h`}>
        <div className="row between centered">
          <h2 id={`${id}-h`}>{t("{domain} is ready", { domain })}</h2>
          {minimize}
        </div>
        <p className="muted small">
          {t("Cloned from {live}; the address was changed in {count} places.", {
            live: cloned.live,
            count: cloned.replaced,
          })}{" "}
          {t("Mail goes to Mailpit, search engines are kept away, and scheduled tasks can't call outside services.")}
        </p>
        {job.startedAt && job.endedAt && <p className="muted small">{t("Took {time}.", { time: duration(t, (job.endedAt - job.startedAt) / 1000) })}</p>}
        {cloned.notes.map((n) => (
          <p key={n} className="warn small">
            {n}
          </p>
        ))}
        {job.source?.kind !== "files" && (
          <p className="muted small">
            {t("Work on it here, then send your changes to the live site from Manage › Servers & Git › Live site › Push to live. Stackyard backs up the live site before every push.")}
          </p>
        )}
        <div className="row wrap">
          <button type="button" className="btn" onClick={() => api.openLocalPage(cloned.url)}>
            {t("Open site")}
          </button>
          <button type="button" className="btn" onClick={() => api.openLocalPage(`${cloned.url.replace(/\/$/, "")}/wp-admin/`)}>
            {t("Open WP Admin")}
          </button>
          <button type="button" className="btn" onClick={() => void api.openSiteFolder(domain).catch(() => {})}>
            {t("Open folder")}
          </button>
          <button
            type="button"
            className="btn primary"
            onClick={() => {
              closeClone(id);
              onCloned(domain);
            }}
          >
            {t("Done")}
          </button>
        </div>
      </section>
    );
  }

  return (
    <section className="card stack" aria-labelledby={`${id}-h`}>
      <div className="row between centered">
        <h2 id={`${id}-h`}>
          {job.state === "running"
            ? t("Cloning {domain}", { domain })
            : job.state === "paused"
              ? t("{domain} is paused", { domain })
              : t("{domain} was not cloned", { domain })}
        </h2>
        {minimize}
      </div>
      {job.from && <p className="muted small mono">{t("From {live}", { live: job.from })}</p>}
      {job.state === "running" && <CloneProgress clone={job} />}
      {job.error && (
        <p className="error small" role="alert">
          {job.error}
        </p>
      )}
      {job.state === "failed" && job.source && job.source.kind !== "files" && job.source.kind !== "code" && (
        <ConnectionCheck run={() => wp.cloneCheck(job.source!)} />
      )}
      <div className="row">
        {job.state === "running" ? (
          <>
            <button
              type="button"
              className="btn"
              onClick={() => pauseClone(id)}
              title={t("Stops downloading for now, so other clones get the full speed; Resume goes on from here")}
            >
              {t("Pause")}
            </button>
            <button type="button" className="btn" onClick={() => stopClone(id)}>
              {t("Stop")}
            </button>
          </>
        ) : job.state === "paused" ? (
          <>
            <button type="button" className="btn primary" onClick={() => retryClone(id)}>
              {t("Resume")}
            </button>
            <button type="button" className="btn ghost" onClick={() => closeClone(id)}>
              {t("Close")}
            </button>
          </>
        ) : (
          <>
            <button type="button" className="btn primary" onClick={() => retryClone(id)}>
              {t("Try again")}
            </button>
            <button type="button" className="btn" onClick={() => editClone(id)}>
              {t("Change settings")}
            </button>
            <button type="button" className="btn ghost" onClick={() => closeClone(id)}>
              {t("Close")}
            </button>
          </>
        )}
      </div>
      {job.state === "failed" && (
        <p className="muted small">{t("Trying again continues where it stopped; files already downloaded are kept.")}</p>
      )}
      {job.state === "paused" && (
        <p className="muted small">{t("Resume continues where it stopped; files already downloaded are kept, also after Stackyard restarts.")}</p>
      )}
    </section>
  );
}
