// Typed wrappers around the Tauri commands in src-tauri/src/lib.rs.
// Outside Tauri (plain `npm run dev` in a browser) an in-memory stand-in
// is used so the screens can be developed and previewed without the core.

import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import type { SiteItem } from "./siteGroups";
import { inWordPress, previewCheck } from "./previewHelpers";

export { inWordPress, previewCheck };

/** Stackyard's data folder (runtimes, services, databases, settings, logs). */
export type RemoveExtras = {
  /** The site's own database; null when it has none or another site uses it. */
  database: { server: string; name: string } | null;
  database_shared: boolean;
  /** Backups, settings, logs and certificates kept about the site. */
  files: string[];
};

export type PhpCheck = {
  php: string;
  files: number;
  more: boolean;
  issues: { part: string; file: string; line: number; level: "breaks" | "warns"; what: string; detail: string }[];
  clean: string[];
};

export type DataFolder = { path: string; can_move: boolean; move_error: string | null };

export type LanguageFile = { code: string; name: string; strings: Record<string, string> };
export type LanguageFiles = {
  folder: string;
  languages: LanguageFile[];
  problems: { file: string; problem: string }[];
};

/** A file people may edit by hand, as the core read it (see stackyard-core interface.rs). */
export type InterfaceFile = {
  path: string;
  values: Record<string, unknown>;
  /** What is wrong with the file and where, when it is not valid TOML. */
  error: string | null;
};

/** Color themes added to the themes folder (see stackyard-core themes.rs). */
export type ThemeFiles = {
  folder: string;
  themes: { id: string; name: string; kind: "dark" | "light" | "high-contrast"; colors: Record<string, string> }[];
  problems: { file: string; problem: string }[];
};

/** Which hand-editable file: `settings.toml` or `keybindings.toml`. */
export type InterfaceFileName = "settings" | "keybindings";

export type SiteDatabase = { server: "mysql" | "postgres"; name: string };

/** A site's own settings, beyond its runtime version. */
export type SiteSettings = {
  /** Folder served, inside the project; null lets Stackyard pick it. */
  root?: string | null;
  env?: Record<string, string>;
  /** php.ini values for this site only. */
  php?: Record<string, string>;
  command?: string | null;
  database?: SiteDatabase | null;
  /** An app with no local address of its own. */
  no_address?: boolean;
  /** The web server follows the site's .htaccess rules, as far as they convert. */
  htaccess?: boolean;
  /** Names under the address that reach the site too, e.g. "api". */
  subdomains?: string[];
};

export type SiteSettingsInfo = {
  domain: string;
  tld: string;
  https: boolean;
  settings: SiteSettings;
  parked: boolean;
  detected_root: string;
  detected_database: SiteDatabase | null;
  php: boolean;
  port: number | null;
  /** The project folder. */
  folder: string;
};

/** What a site move did; `left_behind` is the old folder when some of it could not be removed. */
export type MovedSite = { sites: Site[]; path: string; left_behind: string | null };
export type SiteMoveProgress = { site: string; done: number; total: number };

export type SiteBackup = { site: string; file: string; size: number; created: number; database: string | null };

/** What a backup or export wrote. */
export type Packed = { path: string; size: number; files: number; database: string | null; warning: string | null };

export type SiteFile = {
  name: string;
  domain: string;
  runtime: string | null;
  database: string | null;
  created: number;
  made_by: string;
  folder: string;
};

export type SiteCheckReport = {
  start: string;
  pages: { url: string; status: number; ms: number; bytes: number; title: string | null; notes: string[] }[];
  broken: { url: string; on: string; status: number; error: string | null }[];
  cut: boolean;
  exported: string | null;
  files: number;
};
/** A change noted beside the site's preview, kept in `.stackyard-requests.md`. */
export type PreviewRequest = { page: string; text: string; done: boolean };
export type PreviewNotes = {
  requests: PreviewRequest[];
  /** Whether the site's AGENTS.md has Stackyard's part. */
  agents: boolean;
  /** The open requests as a prompt for an AI tool. */
  prompt: string;
};

export type CustomService = {
  id: string;
  file: string;
  name: string;
  role: string;
  ports: number[];
  web: string | null;
  error: string | null;
  state: { state: "stopped" } | { state: "running"; pid: number } | { state: string };
};
export type MoveInTool = "xampp" | "laragon" | "local" | "studio";
export type MoveInServer = { mysqld: string; data: string; passwords: string[] };
export type MoveInSite = {
  tool: MoveInTool;
  name: string;
  path: string;
  database: string | null;
  server: MoveInServer | null;
  sqlite: boolean;
};
/** One install of another tool, with its sites; `taken[i]` says why site i can't be added. */
export type MoveInFound = { tool: MoveInTool; root: string; sites: MoveInSite[]; taken: (string | null)[] };
export type MoveInResult = {
  added: string[];
  databases: { from: string; name: string; tables: number; rows: number; mismatched: [string, number, number][] }[];
  problems: string[];
};
export type WorkspaceSite = { name: string; domain: string; file: string; has_database: boolean; size: number };
export type WorkspaceContents = {
  format: number;
  created: number;
  made_by: string;
  sites: WorkspaceSite[];
  has_settings: boolean;
  left_out: [string, string][];
};
export type WorkspaceSummary = { added: string[]; skipped: [string, string][]; notes: string[]; settings_replaced: boolean };
/** Which site a workspace export or import is on, and what it is doing. */
export type WorkspaceProgress = { site: string; index: number; total: number } & Partial<PackProgress>;
export type WebhookReply = { status: number; body: string; error: string | null };
/** A visit through a site's public link (see stackyard-core sharelog.rs). */
export type ShareVisit = {
  id: string;
  time: number;
  method: string;
  uri: string;
  status: number;
  duration_ms: number;
  size: number;
  ip: string;
  headers: Record<string, string>;
};
export type Webhook = {
  id: number;
  at: number;
  method: string;
  path: string;
  headers: [string, string][];
  body: string;
  size: number;
  reply: WebhookReply | null;
};
export type WebhookStatus = { on: boolean; url: string | null; public_url: string | null; forward: string; requests: Webhook[] };
export type ShareProvider = "cloudflare" | "ssh";
/** A public link while it is up. `password` is empty for none (user name `guest`); `expires` is ms since 1970, 0 for never. */
export type ShareLink = { site: string; url: string | null; password: string; expires: number; provider: ShareProvider };
/** How a new link is made: `minutes` 0 never ends. */
export type ShareOptions = { password: string; minutes: number; provider: ShareProvider };
/** What a site backup, export, restore or import is doing. `site` is the domain, or the file being imported. */
export type PackProgress = { site: string } & (
  | { stage: "database" | "loading" }
  | { stage: "files" | "unpacking"; done: number; total: number }
);
/** cloudflared being downloaded, then Cloudflare being asked for an address. `site` is empty for a plain download. */
export type ShareProgress = {
  site: string;
  step: "resolving" | "downloading" | "unpacking" | "connecting" | "ended";
  done?: number;
  total?: number | null;
};
export type ShareStatus = { cloudflared: string | null; links: ShareLink[]; web_running: boolean };

export type PhpMyAdminStatus = {
  installed: string | null;
  enabled: boolean;
  installing: boolean;
  url: string | null;
  local_url: string | null;
  problem: string | null;
};

export type SetupOffer = {
  id: string;
  name: string;
  group: "runtime" | "service";
  description: string;
  /** Runtimes: the version setup installs. */
  version: string | null;
  recommended: boolean;
};

export type SetupChoices = { sites_folder: string; install: string[] };

export type SetupStatus = {
  needed: boolean;
  home: string;
  default_home: string;
  default_sites_folder: string;
  /** An earlier installation's folder, whose files move along to a new folder. */
  existing: string | null;
  /** Picked before a restart, waiting to be applied. */
  choices: SetupChoices | null;
  move_error: string | null;
  offers: SetupOffer[];
};

export type RuntimeKind = "php" | "node" | "python" | "go" | "java" | "bun" | "deno" | "dotnet";

export type RuntimeVersion = {
  version: string;
  /** Exact installed release, e.g. "8.4.26"; null when not installed. */
  installed: string | null;
  default: boolean;
  installing: boolean;
};

export type RuntimeFamily = {
  kind: RuntimeKind;
  name: string;
  available: boolean;
  versions: RuntimeVersion[];
};

export type RemoteStatus = { allowed: boolean; on: boolean; connected: boolean; error: string | null; since: string | null };
export type RemoteCode = { code: string; kind: "phone" | "ai"; expires_in: number; phone_url: string; mcp_url: string; qr?: string | null };
export type RemoteToken = { id: string; kind: "phone" | "ai"; name: string | null; created_at: string; last_used_at: string | null };
export type RemoteTokens = { tokens: RemoteToken[]; connected: boolean; mcp_url: string; phone_url: string };
export type AgentReport = { title: string; site: string | null; state: "working" | "waiting" };

export type AiModel = { name: string; size: number; modified_at: string };
export type AiModelProgress = { name: string; status: string; total?: number | null; completed?: number | null; error?: string | null };

/** An installed runtime or service with a newer patch release. */
export type PendingUpdate = {
  kind: "runtime" | "service";
  id: string;
  version: string;
  name: string;
  installed: string;
  newest: string;
};

export type UpdateAllCheck = { pending: PendingUpdate[]; checked: number; failed: string[] };

export type UpdateAllProgress = {
  key: string;
  state: "working" | "done" | "failed";
  step?: { step: "resolving" | "downloading" | "unpacking"; done?: number; total?: number | null };
  error?: string;
};

export type InstallProgress = {
  kind: RuntimeKind;
  version: string;
  step: "resolving" | "downloading" | "unpacking";
  done?: number;
  total?: number | null;
};

export type ServiceState =
  | { state: "stopped" }
  | { state: "running"; pid: number }
  | { state: "restarting"; attempt: number }
  | { state: "crashed"; code: number | null }
  /** Stopped after a while without use; the next connection starts it. */
  | { state: "sleeping" };

/** A command kept running beside a site, e.g. `php artisan queue:work`. */
export type Worker = { name: string; command: string; auto_start: boolean };
export type WorkerView = Worker & { id: string; state: ServiceState };
/** stackyard.toml in a project folder, and what applying it would change. */
export type ProjectFileView = { path: string; exists: boolean; changes: string[]; services: string[]; problem: string | null; parked: boolean };
/** A site saved as a starting point for new sites. */
export type Blueprint = { id: string; name: string; runtime: string; has_database: boolean; size: number; created: number };
/** A site made from another (a duplicate or a blueprint). */
export type CopiedSite = { sites: Site[]; domain: string; notes: string[] };
/** Start with Windows (in the tray) and starting the services on open. */
export type StartupSettings = { available: boolean; with_windows: boolean; start_services: boolean };
/** The site on a phone on the same Wi-Fi. */
export type PhoneLink = { on: boolean; url: string | null; qr: string | null };

/** A site's cache in Redis (see stackyard-core sitecache.rs). */
export type SiteCache = {
  kind: "wordpress" | "laravel" | "other";
  on: boolean;
  prefix: string;
  /** `.env` lines that reach Redis, to copy. */
  lines: string[];
  redis_installed: boolean;
  redis_running: boolean;
  port: number;
};
/** A copy of a site to try changes on (see stackyard-core copies.rs). */
export type CopyInfo = {
  name: string;
  domain: string;
  parent: string;
  folder: string;
  created: number;
  database?: SiteDatabase;
  parent_database?: SiteDatabase;
  shared?: string[];
  merged?: number;
};
export type CopyFileChange = { path: string; what: "added" | "changed" | "deleted"; conflict: boolean; size: number };
export type CopyChanges = { copy: CopyInfo; files: CopyFileChange[]; site_only: number };
export type CopyMerged = { files: number; skipped: number; undo: string };
/** A running process's memory, CPU time and time up. */
export type ServiceUsage = { id: string; memory: number; cpu_ms: number; processes: number; uptime_s: number };
/** A site's .htaccess files as web server rules. */
export type HtaccessReport = { caddy: string[]; done: string[]; left: string[]; files: string[] };
export type SiteWorkers = { workers: WorkerView[]; suggestions: Worker[]; parked: boolean };

export type Service = {
  id: string;
  name: string;
  /** Release line, e.g. "8.4". */
  version: string;
  ports: number[];
  role: string;
  /** Page to open while it runs, if any. */
  web: string | null;
  /** How apps connect, e.g. "mongodb://127.0.0.1:27017". */
  connect: string | null;
  /** Exact installed release, or null. */
  installed: string | null;
  installing: boolean;
} & ServiceState;

export type ServiceProgress = Omit<InstallProgress, "kind" | "version"> & { id: string };

/** A shell the terminal can start. */
export type ShellChoice = { id: string; name: string };
/** A running terminal. */
export type ConsoleInfo = {
  id: number;
  folder: string | null;
  label: string | null;
  shell: string;
  /** The terminal window it shows in (`terminal-…`); null for the main window. */
  window: string | null;
};
/** An AI tool installed with npm whose program is gone; installing it again fixes it. */
export type BrokenTool = { id: string; name: string; command: string; reinstall: string };
export type ConsoleOpened = { id: number; broken: BrokenTool[] };

/** A code editor a site's folder can be opened in. */
export type CodeEditor = { id: string; name: string; installed: boolean };
export type CodeEditors = {
  /** The editor Open in editor uses. */
  current: string;
  /** What was picked in Settings; null uses VS Code (or the first installed one). */
  chosen: string | null;
  list: CodeEditor[];
};

export type Site = {
  name: string;
  domain: string;
  url: string;
  /** The `.localhost` address, which works before system setup. */
  local_url: string;
  path: string;
  /** The folder the web server serves, e.g. the project's `public/`. */
  root: string;
  runtime: string;
  framework: string | null;
  https: boolean;
  /** Found in a parked folder; remove it by unparking the folder. */
  parked: boolean;
  /** Has a local address of its own (`name.stack`). An app without one
   * opens on its port or its `.localhost` name, given in `url`. */
  address: boolean;
  /** Why the site cannot work yet, if it cannot. */
  problem: string | null;
  /** The runtime versions the project uses, for the version pickers. */
  versions: SiteVersion[];
  /** What the site is for, and the folder the editor, terminal and Git open. */
  project: SiteProject;
};

export type ProjectKind = "website" | "wordpress-theme" | "wordpress-plugin" | "php-package" | "node-app";
/** What a project is: an app or a site. Projects lists both. */
export type Category = "app" | "site";
/** A list of projects: all of them (Projects), or only apps or sites. */
export type ListKind = Category | "all";
export type SiteProject = {
  kind: ProjectKind;
  category: Category;
  /** The project's own folder: for a theme or plugin, not the WordPress it is tried in. */
  folder: string;
};

/** Every kind of project, in the order the pickers show them. */
export const projectKinds: { id: ProjectKind; name: string; hint: string }[] = [
  { id: "website", name: "Website", hint: "A website or web app: WordPress, Laravel, a static site and more" },
  { id: "wordpress-theme", name: "WordPress theme", hint: "A theme in its own folder; set its version and build its .zip in Manage" },
  { id: "wordpress-plugin", name: "WordPress plugin", hint: "A plugin in its own folder; set its version and build its .zip in Manage" },
  { id: "php-package", name: "PHP package", hint: "A PHP library, served with PHP so you can try it in a page" },
  { id: "node-app", name: "Node.js app", hint: "A Node.js app; Stackyard runs its dev server" },
];
/** The two kinds of project, in the order the side bar and New show them. */
export const categories: { id: Category; name: string; plural: string; hint: string }[] = [
  { id: "app", name: "App", plural: "Apps", hint: "Something you build that isn't a website: scripts, a server, a WordPress plugin or theme. It needs no address" },
  { id: "site", name: "Site", plural: "Sites", hint: "A website at its own address: WordPress, WooCommerce, Laravel, Astro, React and more" },
];
/** What each list is called and says, Projects being both kinds. */
export const lists: Record<ListKind, { name: string; plural: string; hint: string }> = {
  all: { name: "Project", plural: "Projects", hint: "Every app and site you have in Stackyard" },
  app: categories[0],
  site: categories[1],
};

/** A WordPress theme or plugin: built in its own folder, with a version and a .zip. */

/** The one address to show for a site: its own (`https://blog.stack`)
 * once its name works, else the `.localhost` one that works already.
 * Each site is checked on its own, so a new site waiting for setup
 * leaves the others on their own names. */
export const siteAddress = (site: Site, system: SystemStatus | null) =>
  !system || system.ready_domains.includes(site.domain.toLowerCase()) ? site.url : site.local_url;

/** The database a site uses and the server that holds it. */
/** How much a part of a site's files holds; `items` counts themes or plugins. */
export type SizePart = { files: number; bytes: number; items: number };
export type FileSizes = {
  core: SizePart;
  themes: SizePart;
  plugins: SizePart;
  uploads: SizePart;
  other: SizePart;
  /** Caches and backups inside the site (a clone leaves them out). */
  skipped: SizePart;
  /** False when counting stopped partway. */
  complete: boolean;
};
/** A PHP setting in a copied site that names a path only its live server has. */
export type LivePathFinding = {
  /** Relative to the site's folder. */
  file: string;
  line: number;
  directive: string;
  value: string;
  /** The part of the value this computer doesn't have. */
  missing: string;
  /** An `.htaccess` line: only Apache reads it, the web server here doesn't. */
  apache_only: boolean;
};
/** Something left from the live server that does no harm here. */
export type LivePathLeftover = { file: string; text: string };
/** A file Fix live-server paths changed, and the copy kept of it. */
export type LivePathChanged = { file: string; backup: string };
export type LivePathsReport = {
  findings: LivePathFinding[];
  leftovers: LivePathLeftover[];
  /** Files switched off by an earlier fix, which Undo puts back. */
  changed: LivePathChanged[];
};
/** What the site's PHP answered for the home page. */
export type PageCheck = {
  status: number;
  /** 2xx or 3xx with no PHP error. */
  ok: boolean;
  error: string | null;
  /** A file PHP couldn't open that this computer doesn't have. */
  missing: string | null;
  millis: number;
};
export type LivePathsFixed = {
  changed: LivePathChanged[];
  restarted: boolean;
  check: PageCheck | null;
  check_error: string | null;
};
export type LivePathsUndone = { restored: string[]; restarted: boolean };
/** A site's size when it was last measured. */
export type SiteSize = {
  /** Files split into WordPress's parts; otherwise all in `files.other`. */
  wordpress: boolean;
  files: FileSizes;
  database: string | null;
  /** Null when it could not be read, e.g. PostgreSQL not running. */
  database_bytes: number | null;
  total: number;
  /** Seconds since 1970. */
  measured: number;
};
export type SiteDb = {
  database: string;
  /** `mysql`, `mariadb` or `postgres`; null when no installed server has it yet. */
  service: string | null;
  service_name: string | null;
  installed: boolean;
  running: boolean;
  /** Another server on the same port that has to stop first, by name. */
  blocked_by: string | null;
  blocked_by_id: string | null;
  /** Started along with the web server. */
  start_with_web: boolean;
  /** Whether the server's data folder has the database; false for a copy whose database never came along. */
  found: boolean;
};

export type SiteVersion = {
  kind: RuntimeKind;
  version: string;
  installed: boolean;
  /** Saved with the site, pinned in a version file, or the default. */
  from: "site" | "pinned" | "default" | "newest";
  /** The version file that decides, e.g. `.nvmrc`, when one does. */
  file: string | null;
  /** Whether "Default" can be picked. */
  can_unset: boolean;
};

export type DefenderExclusions = { paths: string[]; processes: string[] };

/** Windows Defender exclusions for the sites, Stackyard's data and its servers. */
/** Sleep when idle: MySQL, MariaDB and PHP stop after a while unused and start on the next visit. */
export type SleepSettings = {
  on: boolean;
  minutes: number;
  keep_databases: boolean;
  keep_php: boolean;
};

/** One result of Fix problems on Home. */
export type DoctorCheck = {
  area: string;
  level: "ok" | "warn" | "fail";
  title: string;
  detail: string;
  /** `system-setup` and `cleanup` are done by the window; the rest by doctorFix. */
  fix: { id: string; label: string } | null;
};

/** One PHP version's settings from its php.ini (Runtimes screen). */
/** One dump() or dd() call from a web page. */
export type Dump = {
  /** Milliseconds since 1970. */
  time: number;
  host: string;
  uri: string;
  method: string;
  file: string;
  line: number;
  text: string;
};

export type PhpSettings = {
  version: string;
  ini: string;
  limits: { key: string; value: string }[];
  opcache: boolean;
  extensions: { name: string; on: boolean }[];
  xdebug: { installed: boolean; on: boolean; mode: string; port: number };
};

export type PhpChange =
  | { kind: "limit"; key: string; value: string }
  | { kind: "extension"; name: string; on: boolean }
  | { kind: "opcache"; on: boolean }
  | { kind: "xdebug"; on: boolean; mode?: string };

/** An AI app Stackyard can add its MCP server to (MCP server screen). */
export type AiApp = {
  id: string;
  name: string;
  file: string;
  /** Its settings folder exists, so it seems installed. */
  found: boolean;
  added: boolean;
  /** Added, but pointing at another copy of Stackyard. */
  outdated: boolean;
};

/** A risky action from an AI tool or a script, waiting for the user's yes. */
export type Approval = { id: string; tool: string; title: string; summary: string; client: string };

/** A new database's own login (Databases screen). */
export type DbLogin = { database: string; user: string; password: string; host: string; port: number; kind: "mysql" | "postgres" };

export type DefenderStatus = {
  supported: boolean;
  wanted: DefenderExclusions;
  missing: DefenderExclusions;
  /** false when Defender's list could not be read (it needs administrator rights) and `missing` comes from what the person said they added. */
  read_from_defender: boolean;
  /** The PowerShell command that adds what is missing, to run as administrator; empty when nothing is missing. */
  command: string;
};

export type SystemStatus = {
  /** What setup would change; empty when everything is set up. */
  needed: string[];
  waiting_for_certificate: boolean;
  resolver: "mac-resolver" | "systemd-resolved" | "hosts-file";
  dns_running: boolean;
  /** Sites whose own name already works (a new one can still wait for setup). */
  ready_domains: string[];
};

export type TerminalStatus = {
  /** The `stackyard` command-line program ships next to the app. */
  available: boolean;
  /** The commands exist and new terminals find them. */
  on: boolean;
  folder: string;
  /** Start-up files, or the Windows Path, that carry the setting. */
  places: string[];
};

export type LogFile = {
  id: string;
  name: string;
  size: number;
  /** Last written, in milliseconds since 1970. */
  modified: number;
};

export type CleanupItem = {
  id: string;
  title: string;
  detail: string;
  size: number;
  /** Safe to remove; picked unless unpicked. */
  recommended: boolean;
  /** Deletes data no download brings back. */
  permanent: boolean;
};

export type CleanupReport = {
  usage: { name: string; size: number }[];
  total: number;
  items: CleanupItem[];
};

export type CleanupOutcome = { freed: number; cleaned: string[]; problems: string[] };

export type UpdateStatus = {
  current: string;
  /** This build knows the key updates are signed with. */
  configured: boolean;
  checking: boolean;
  installing: boolean;
  /** pro: it installs Stackyard Pro over this free build (the licence key was just added). */
  available: { version: string; notes: string | null; pro?: boolean } | null;
  /** Milliseconds since 1970. */
  checked_at: number | null;
  problem: string | null;
  /** What this version brought, from the changelog. */
  whats_new: string | null;
  /** Stackyard has just restarted into this version after an update. */
  just_updated: boolean;
  /** Updates come from the beta channel. */
  beta: boolean;
  /** The version that ran before the last update, for Roll back. */
  previous: string | null;
};

export type UpdateProgress = { done: number; total: number | null };

export type LogChunk = {
  lines: string[];
  /** Pass back to read what was written since. */
  offset: number;
  /** The log started over; what was shown before is gone. */
  reset: boolean;
};

export type McpTool = {
  name: string;
  title: string;
  description: string;
  /** Off until the user allows it: it changes something, or reads what is in databases. */
  action: boolean;
  allowed: boolean;
};

export type McpActivity = {
  /** Milliseconds since 1970. */
  at: number;
  /** The AI tool, as it named itself. */
  client: string;
  tool: string;
  summary: string;
  ok: boolean;
  error?: string;
};

export type McpStatus = {
  /** How to add Stackyard to AI tools; null when the command-line program is missing. */
  setup: { program: string; claude_code: string; json: string; codex: string; chatgpt_web: string } | null;
  tools: McpTool[];
  /** Newest first. */
  activity: McpActivity[];
  /** Risky actions wait for the user's approval in the window. */
  ask_first: boolean;
};

export type Module = {
  id: string;
  name: string;
  group: "runtime" | "service" | "feature";
  description: string;
  on_by_default: boolean;
  available: boolean;
  enabled: boolean;
};

export type DbServer = { id: string; name: string; version: string | null };
export type DbServerStatus = { server: DbServer | null; problem: string | null };
export type Database = { name: string; tables: number; size: number };
export type DbTable = { name: string; rows: number; size: number; kind: string };
export type ResultSet = { columns: string[]; rows: (string | null)[][]; truncated: boolean };
/** "postgres" for PostgreSQL; MySQL and MariaDB are "mysql". */
export type DbKind = "mysql" | "postgres";
export type DbBackup = { server: DbKind; database: string; file: string; size: number; created: number };

export type TaskInput = {
  name: string;
  command: string;
  folder: string;
  schedule: string;
  enabled: boolean;
};

export type TaskRun = {
  /** Milliseconds since 1970. */
  started: number;
  took_ms: number;
  outcome: "succeeded" | "failed" | "stopped" | "could-not-start";
  exit_code: number | null;
  message: string | null;
  by_hand: boolean;
};

export type Task = TaskInput & {
  id: string;
  /** e.g. "Every day at 02:30"; null for schedules shown as written. */
  description: string | null;
  next_run: number | null;
  last: TaskRun | null;
  running_since: number | null;
  /** Something that stops it from running, e.g. a folder that is gone. */
  problem: string | null;
};

export type SchedulePreview = { description: string | null; runs: number[] };

export type TldInfo = { tld: string; warning: string | null };

export type NewSite = { name: string; path: string; runtime: string; https: boolean; kind?: ProjectKind; category?: Category; address?: boolean };
/** A theme or plugin project; its WordPress is made with it. */
export type NewProject = { name: string; kind: ProjectKind; path: string; https: boolean };

/** A WordPress theme or plugin project's header and where its zips go. */
export type WpPackage = {
  slug: string;
  /** The file with the header: style.css, or the plugin's main .php. */
  main_file: string | null;
  name: string | null;
  version: string | null;
  builds: string;
  /** The WordPress Stackyard made for it before, while it is still there. */
  old_wordpress: string | null;
};

export type WpBuilt = { path: string; files: number; bytes: number };

export type RemoteProtocol = "sftp" | "ftps" | "ftp" | "plugin";

export type RemoteConnection = {
  id: string;
  site: string;
  name: string;
  protocol: RemoteProtocol;
  host: string;
  port: number;
  user: string;
  key_file?: string | null;
  /** The folder on the server that matches the site's folder. */
  remote_dir: string;
  /** Part of the site's folder to transfer; empty means all of it. */
  local_dir: string;
  skip: string[];
  /** The trusted server key (SFTP) or certificate (FTPS). */
  server_key?: string | null;
  /** Upload requests sent at once through the plugin; unset is 3. */
  at_once?: number | null;
  has_password: boolean;
  busy: boolean;
};

export type RemoteConnections = { connections: RemoteConnection[]; secret_store: string };

export type RemoteInput = {
  site: string;
  name: string;
  protocol: RemoteProtocol;
  host: string;
  port: number | null;
  user: string;
  key_file: string | null;
  remote_dir: string;
  local_dir: string;
  skip: string[];
  /** Upload requests at once through the plugin (1-8); null keeps the saved number. */
  at_once?: number | null;
  /** null keeps the saved password; "" removes it. */
  password: string | null;
};

export type RemoteTest = {
  start_dir: string | null;
  error: string | null;
  /** A certificate the system does not trust, which can be trusted by hand. */
  certificate: string | null;
  key_changed: boolean;
};

export type ConnectionStage = "find" | "reach" | "handshake" | "login" | "session" | "files" | "commands";
/** Whose side a connection problem is on. */
export type ConnectionWhose = "internet" | "server" | "access" | "stackyard";
export type ConnectionStep = {
  stage: ConnectionStage;
  status: "ok" | "failed" | "warning" | "skipped";
  detail: string;
  whose?: ConnectionWhose;
  /** What to try. */
  fix?: string;
};
export type ConnectionReport = {
  steps: ConnectionStep[];
  server_key?: string;
  /** An FTPS certificate the system does not trust, which can be trusted by hand. */
  certificate?: string;
  key_changed: boolean;
};

export type RemoteEntry = { name: string; dir: boolean; size: number; modified: number | null };
export type RemoteListing = { dir: string; root: string; entries: RemoteEntry[] };
export type TransferDirection = "upload" | "download";
/** Which files a transfer copies; files missing on the other side always go. */
export type TransferCompare = "changed" | "newer" | "different" | "size" | "missing" | "all";

export type PlannedFile = {
  path: string;
  action: "upload" | "download" | "delete-remote" | "delete-local";
  reason: "new" | "changed" | "extra" | "picked";
  size: number;
};

/** Files saved in the site folder since the last look, from watching it. */
export type WatchCheck = { saved: PlannedFile[]; gone: string[]; started: boolean };

export type TransferPlan = {
  direction: TransferDirection;
  files: PlannedFile[];
  bytes: number;
  unchanged: number;
  /** Files that differ but stay as they are on each side, such as a WordPress site's own wp-config.php. */
  kept_apart: string[];
  /** Files and folders the ignore list left out, e.g. `.claude` or `node_modules`. */
  ignored: string[];
};

/** A file's text in the site folder and on the server; a side is null when the file isn't there (or is too big, or not text). */
export type FileCompare = {
  local: string | null;
  server: string | null;
  local_size: number | null;
  server_size: number | null;
  binary: boolean;
  too_big: boolean;
};

/** The ignore list: what never goes to a server or comes back from one. */
export type UploadIgnore = {
  /** What Stackyard leaves out unless changed. */
  defaults: string[];
  /** The list for every site. */
  all: string[];
  /** `all` was changed from the defaults. */
  changed: boolean;
  /** The site's own entries; `!name` takes a name off the list for that site. */
  site: string[];
  /** What the site leaves out in the end (`all` when no site was asked for). */
  used: string[];
};
export type TransferOutcome = {
  done: number;
  bytes: number;
  failed: { path: string; error: string }[];
  stopped: boolean;
  /** The backup that can undo this upload, when it replaced, added or deleted server files. */
  backup?: string;
};
/** An upload that can be undone: the server's old copies are kept on this computer. */
export type RemoteBackup = {
  id: string;
  at: number;
  connection: string;
  replaced: string[];
  added: string[];
  deleted: string[];
  /** Replaced or deleted without a copy (over 100 MB). */
  not_kept: string[];
  bytes: number;
};

export type RemoteProgress = { id: string } & (
  | {
      step: "scanning";
      /** Which side is being listed. */
      side: "local" | "server";
      folder: string;
      found: number;
      /** About how many files this side holds, from the last compare or the other side's count; null when there is no guess. */
      expected: number | null;
    }
  | { step: "transfer"; index: number; total: number; path: string; done: number; size: number }
);

export type GitChange = {
  path: string;
  kind: "added" | "modified" | "deleted" | "renamed" | "new" | "conflict";
};

export type GitCommit = {
  hash: string;
  /** First parent first; two or more for a merge. */
  parents: string[];
  subject: string;
  author: string;
  /** Seconds since 1970. */
  time: number;
  /** e.g. "HEAD -> main", "origin/main", "tag: v1.0". */
  refs: string[];
};
export type GitBranch = { name: string; current: boolean; remote: boolean; upstream: string | null };
export type GitHistory = { commits: GitCommit[]; more: boolean; branches: GitBranch[] };

export type GitStatus = {
  installed: boolean;
  repo: boolean;
  /** The repository's top folder, when the site is inside a larger one. */
  root: string | null;
  branch: string | null;
  upstream: string | null;
  ahead: number;
  behind: number;
  remote: string | null;
  changes: GitChange[];
  more_changes: number;
  identity: boolean;
};
/** A project a new site can start as, instead of an empty folder. */
export type Starter = { id: string; name: string; description: string; category: Category };
export type NewStarterSite = { name: string; starter: string; path: string; https: boolean; category?: Category; address?: boolean };
export type StarterProgress = { name: string; message: string };

export type ImageFormat = "webp" | "avif" | "same";
export type ImageOptions = {
  formats: ImageFormat[];
  quality: number;
  max_width: number | null;
  /** With max_width: every image this many pixels high, cut from the middle. Null keeps the shape. */
  height: number | null;
  /** Null puts new files next to the originals. */
  out_dir: string | null;
  /** Overwrite originals with smaller JPG/PNG copies. */
  replace: boolean;
};
export type ImageMade = { format: ImageFormat; path: string; size: number; skipped: string | null };
export type ImageResult = { source: string; size: number; made: ImageMade[]; error: string | null };
export type ImagesFound = { count: number; size: number };
export type ImagesProgress = { done: number; total: number; result: ImageResult };

export type VideoFormat = "mp4" | "webm" | "gif";
export type VideoQuality = "small" | "balanced" | "high";
export type VideoOptions = {
  formats: VideoFormat[];
  quality: VideoQuality;
  max_width: number | null;
  /** Leave the sound out. */
  mute: boolean;
  out_dir: string | null;
};
export type VideoMade = { format: VideoFormat; path: string; size: number; skipped: string | null };
export type VideoResult = { source: string; size: number; made: VideoMade[]; error: string | null };
export type VideosProgress = {
  done: number;
  total: number;
  current: string | null;
  format: VideoFormat | null;
  percent: number | null;
  result: VideoResult | null;
};
export type FfmpegStatus = {
  /** The FFmpeg that will be used; null when there is none yet. */
  path: string | null;
  /** Stackyard downloaded it, so it can remove it. */
  downloaded: boolean;
  version: string | null;
  installing: boolean;
};
export type AiTokens = { input: number; output: number; cache_write: number; cache_read: number };

/** What Claude Code and Codex spent, read from their logs on this computer. */
export type AiSpend = {
  days: number;
  rows: {
    site: string | null;
    folder: string;
    tool: "claude-code" | "codex";
    model: string;
    tokens: AiTokens;
    /** null when the model's price is not known. */
    cost: number | null;
    sessions: number;
  }[];
  per_day: { day: string; cost: number; tokens: number }[];
  cost: number;
  tokens: AiTokens;
  sessions: number;
  unpriced: string[];
  prices_checked: string;
  sources: string[];
};

export type AiTool = {
  id: string;
  name: string;
  maker: string;
  about: string;
  package: string;
  /** What you type to start it, e.g. "claude". */
  command: string;
  min_node: number;
  docs: string;
  /** Installed version; null when not installed. */
  installed: string | null;
  /** The Node.js version it runs on. */
  node: string | null;
  /** Newest version on npm, once checked. */
  latest: string | null;
  update: boolean;
  installing: boolean;
};
export type AiProgress = { id: string; text: string };
export type FfmpegProgress = { step: "resolving" | "downloading" | "unpacking"; done?: number; total?: number | null };

export interface Api {
  listRuntimes(): Promise<RuntimeFamily[]>;
  installRuntime(kind: RuntimeKind, version: string): Promise<RuntimeFamily[]>;
  uninstallRuntime(kind: RuntimeKind, version: string): Promise<RuntimeFamily[]>;
  setDefaultRuntime(kind: RuntimeKind, version: string): Promise<RuntimeFamily[]>;
  /** Calls `handler` for install progress; resolves to an unsubscribe function. */
  onInstallProgress(handler: (p: InstallProgress) => void): Promise<() => void>;
  listServices(): Promise<Service[]>;
  installService(id: string): Promise<Service[]>;
  uninstallService(id: string): Promise<Service[]>;
  startService(id: string): Promise<Service[]>;
  /** Starts every installed, switched-on service; `problems` says which could not start and why. */
  startAllServices(): Promise<{ services: Service[]; problems: string[] }>;
  stopService(id: string): Promise<Service[]>;
  serviceLog(id: string): Promise<string[]>;
  openLocalPage(url: string): Promise<void>;
  onServiceProgress(handler: (p: ServiceProgress) => void): Promise<() => void>;
  getTld(): Promise<TldInfo>;
  setTld(value: string): Promise<TldInfo>;
  /** Translation files added to the languages folder in Stackyard's home. */
  languageFiles(): Promise<LanguageFiles>;
  openLanguagesFolder(): Promise<void>;
  /** The `[interface]` section of settings.toml: the window's own settings. */
  interfaceSettings(): Promise<InterfaceFile>;
  saveInterfaceSettings(values: Record<string, unknown>): Promise<void>;
  keybindings(): Promise<InterfaceFile>;
  saveKeybindings(values: Record<string, unknown>): Promise<void>;
  /** Shows the file in the file manager (made first if missing) to open in an editor. */
  showInterfaceFile(file: InterfaceFileName): Promise<void>;
  /** Color themes in the themes folder, and files there that can't be used. */
  themeFiles(): Promise<ThemeFiles>;
  /** Copies a VS Code theme (.json) or extension (.vsix) in; returns the ids added. */
  importTheme(path: string): Promise<string[]>;
  removeTheme(id: string): Promise<void>;
  openThemesFolder(): Promise<void>;
  /** Asks for a VS Code theme file or extension to import. */
  pickThemeFile(title: string): Promise<string | null>;
  listModules(): Promise<Module[]>;
  setModule(id: string, enabled: boolean): Promise<Module[]>;
  /** Sites in the order the user put them in. */
  listSites(): Promise<Site[]>;
  /** The groups and order of the sites, for the Sites screen. */
  siteLayout(): Promise<SiteItem[]>;
  /** Saves the groups and order; every list of sites follows it. */
  setSiteLayout(items: SiteItem[]): Promise<SiteItem[]>;
  /** Picks a runtime version for a site; null goes back to the default. */
  setSiteVersion(domain: string, kind: RuntimeKind, version: string | null): Promise<Site[]>;
  /** Checks a site's code against an installed PHP version before moving to it. */
  phpUpgradeCheck(domain: string, version: string): Promise<PhpCheck>;
  addSite(site: NewSite): Promise<Site[]>;
  /** Makes a theme or plugin project: its folder, with a starting theme or plugin when empty. */
  addProject(project: NewProject): Promise<Site[]>;
  /** Changes what a site is for; the folder stays as it is. */
  setProjectKind(domain: string, kind: ProjectKind): Promise<Site[]>;
  /** Moves an item to Projects, Apps or Sites; one from a parked folder is saved first. */
  setSiteCategory(domain: string, category: Category): Promise<Site[]>;
  listStarters(): Promise<Starter[]>;
  /** Opens the system's file picker for images; empty when cancelled. */
  pickImages(start?: string): Promise<string[]>;
  findImages(paths: string[]): Promise<ImagesFound>;
  optimizeImages(paths: string[], options: ImageOptions): Promise<ImageResult[]>;
  onImagesProgress(handler: (p: ImagesProgress) => void): Promise<() => void>;
  /** Opens the system's file picker for videos; empty when cancelled. */
  pickVideos(start?: string): Promise<string[]>;
  aiTools(): Promise<AiTool[]>;
  /** Shows a system notification. */
  notify(title: string, body: string): Promise<void>;
  /** Tokens and list-price cost of AI coding tools in the last `days` days. */
  aiSpend(days: number): Promise<AiSpend>;
  /** Like aiTools, with the newest version of each from npm. */
  checkAiTools(): Promise<AiTool[]>;
  /** Installs a tool, or updates it to the newest version. */
  installAiTool(id: string): Promise<AiTool[]>;
  removeAiTool(id: string): Promise<AiTool[]>;
  /** Opens a terminal window in `folder` running the tool. */
  openAiTool(id: string, folder: string): Promise<void>;
  /** Opens the tool's install and sign-in guide in the browser. */
  openAiToolDocs(id: string): Promise<void>;
  onAiProgress(handler: (p: AiProgress) => void): Promise<() => void>;
  ffmpegStatus(): Promise<FfmpegStatus>;
  installFfmpeg(): Promise<FfmpegStatus>;
  removeFfmpeg(): Promise<FfmpegStatus>;
  onFfmpegProgress(handler: (p: FfmpegProgress) => void): Promise<() => void>;
  findVideos(paths: string[]): Promise<ImagesFound>;
  optimizeVideos(paths: string[], options: VideoOptions): Promise<VideoResult[]>;
  stopVideos(): Promise<void>;
  onVideosProgress(handler: (p: VideosProgress) => void): Promise<() => void>;
  /** Files and folders dropped on the window. */
  onDrop(handler: (paths: string[]) => void): Promise<() => void>;
  /** Files are dragged over the window (true) or away from it (false). */
  onDragHover(handler: (over: boolean) => void): Promise<() => void>;
  /** Downloads and sets up the project, then adds the site. */
  addStarterSite(site: NewStarterSite): Promise<Site[]>;
  onStarterProgress(handler: (p: StarterProgress) => void): Promise<() => void>;
  /** With `deleteFiles` the project's folder is deleted too. */
  removeSite(name: string, deleteFiles?: boolean, everything?: boolean): Promise<Site[]>;
  /** What "Delete completely" removes besides the site's folders. */
  siteRemoveExtras(name: string): Promise<RemoveExtras>;
  listParked(): Promise<string[]>;
  /** Where new sites get their folder. */
  sitesFolder(): Promise<string>;
  /** Picks where new sites get their folder; answers it as saved. */
  setSitesFolder(path: string): Promise<string>;
  /** Opens the system's folder picker; null when cancelled. */
  pickFolder(title: string, start?: string): Promise<string | null>;
  phpMyAdminStatus(): Promise<PhpMyAdminStatus>;
  /** Downloads phpMyAdmin and adds its site; progress comes as service progress with id "phpmyadmin". */
  installPhpMyAdmin(): Promise<PhpMyAdminStatus>;
  uninstallPhpMyAdmin(): Promise<PhpMyAdminStatus>;
  /** Starts the web server and database if needed, then opens phpMyAdmin in the browser. */
  openPhpMyAdmin(): Promise<void>;
  setupStatus(): Promise<SetupStatus>;
  /** Saves the picks; true when the app restarts to move to the new folder. */
  setupChoose(home: string, sitesFolder: string, install: string[]): Promise<boolean>;
  setupApply(): Promise<void>;
  /** Where Stackyard keeps its data, and why the last move failed. */
  dataFolder(): Promise<DataFolder>;
  /** Saves a new data folder and restarts Stackyard, which moves the files on start. */
  moveDataFolder(folder: string): Promise<void>;
  setupFinish(): Promise<void>;
  parkFolder(path: string): Promise<string[]>;
  unparkFolder(path: string): Promise<string[]>;
  systemStatus(): Promise<SystemStatus>;
  /** Shows the system's password prompt, then applies setup. */
  runSystemSetup(): Promise<SystemStatus>;
  defenderStatus(): Promise<DefenderStatus>;
  /** Records that the person added the Defender exclusions themselves; Stackyard never changes Defender. */
  markDefenderExclusionsAdded(): Promise<DefenderStatus>;
  sleepSettings(): Promise<SleepSettings>;
  siteWorkers(domain: string): Promise<SiteWorkers>;
  saveSiteWorkers(domain: string, workers: Worker[]): Promise<SiteWorkers>;
  workerAction(domain: string, name: string, action: "start" | "stop" | "restart"): Promise<SiteWorkers>;
  workerLog(domain: string, name: string): Promise<string[]>;
  previewWatch(domain: string, on: boolean): Promise<void>;
  onSiteFilesChanged(handler: (domain: string) => void): Promise<() => void>;
  siteCheck(domain: string): Promise<SiteCheckReport>;
  siteExportStatic(domain: string, dest: string): Promise<SiteCheckReport>;
  onSiteCheckProgress(handler: (p: { site: string; url: string; pages: number }) => void): Promise<() => void>;
  /** Writes or updates Stackyard's part of the site's AGENTS.md; returns its path. */
  agentsWrite(domain: string): Promise<string>;
  /** The user's own rules for AI tools in every project. */
  aiRules(): Promise<string>;
  /** Pro remote access: the phone page and AI apps reach this PC through Stackyard Cloud. */
  remoteStatus(): Promise<RemoteStatus>;
  remoteSet(on: boolean): Promise<RemoteStatus>;
  remoteCode(kind: "phone" | "ai"): Promise<RemoteCode>;
  remoteTokens(): Promise<RemoteTokens>;
  remoteRevoke(id: string): Promise<RemoteTokens>;
  /** Tells the app which AI agents run in the terminals, for the phone page. */
  agentStates(list: AgentReport[]): Promise<void>;
  /** Ollama's downloaded models (Ollama must be running). */
  aiModels(): Promise<AiModel[]>;
  aiModelPull(name: string): Promise<AiModel[]>;
  aiModelRemove(name: string): Promise<AiModel[]>;
  onAiModelProgress(handler: (p: AiModelProgress) => void): Promise<() => void>;
  /** Newest patch releases of every installed runtime and service. */
  updateAllCheck(): Promise<UpdateAllCheck>;
  updateAllRun(items: PendingUpdate[]): Promise<{ updated: string[]; failed: [string, string][] }>;
  onUpdateAllProgress(handler: (p: UpdateAllProgress) => void): Promise<() => void>;
  /** Saves the rules; with `apply` copies them into every site, else only into sites with AGENTS.md. Returns sites written. */
  aiRulesSave(text: string, apply: boolean): Promise<number>;
  previewNotes(domain: string): Promise<PreviewNotes>;
  previewNotesSave(domain: string, requests: PreviewRequest[]): Promise<PreviewNotes>;
  customServices(): Promise<CustomService[]>;
  customServiceAction(id: string, action: "start" | "stop" | "restart"): Promise<CustomService[]>;
  customServiceLog(id: string): Promise<string[]>;
  openCustomServicesFolder(): Promise<string>;
  moveInFind(): Promise<MoveInFound[]>;
  moveInBring(sites: { name: string; path: string; database: string | null; server: MoveInServer | null }[]): Promise<MoveInResult>;
  onMoveInProgress(handler: (database: string) => void): Promise<() => void>;
  workspaceDefaultName(): Promise<string>;
  exportWorkspace(dest: string): Promise<WorkspaceContents>;
  inspectWorkspace(path: string): Promise<WorkspaceContents>;
  importWorkspace(path: string, choice: { sites: string[]; settings: boolean }): Promise<WorkspaceSummary>;
  onWorkspaceProgress(handler: (p: WorkspaceProgress) => void): Promise<() => void>;
  webhookStatus(): Promise<WebhookStatus>;
  webhookSwitch(on: boolean): Promise<WebhookStatus>;
  webhookSetForward(forward: string): Promise<WebhookStatus>;
  webhookRequest(id: number): Promise<Webhook>;
  webhookReplay(id: number): Promise<WebhookReply>;
  webhookClear(): Promise<WebhookStatus>;
  webhookPublic(on: boolean): Promise<WebhookStatus>;
  onWebhooksChanged(handler: () => void): Promise<() => void>;
  projectFile(domain: string): Promise<ProjectFileView>;
  htaccessReport(domain: string): Promise<HtaccessReport>;
  phoneLink(domain: string): Promise<PhoneLink>;
  setPhoneLink(domain: string, on: boolean): Promise<PhoneLink>;
  siteCache(domain: string): Promise<SiteCache>;
  setSiteCache(domain: string, on: boolean): Promise<SiteCache>;
  copiesList(parent: string | null): Promise<CopyInfo[]>;
  copyOf(domain: string): Promise<CopyInfo | null>;
  copyCreate(new_: { parent: string; name: string; database: boolean }): Promise<CopyInfo>;
  copyChanges(domain: string): Promise<CopyChanges>;
  copyMerge(domain: string, take: string[]): Promise<CopyMerged>;
  copyUndo(domain: string, id: string): Promise<number>;
  copyMergeDatabase(domain: string): Promise<string>;
  copyRemove(domain: string): Promise<void>;
  onCopyProgress(handler: (p: { parent: string; message: string }) => void): Promise<() => void>;
  serviceUsage(): Promise<ServiceUsage[]>;
  startupSettings(): Promise<StartupSettings>;
  setStartupSettings(withWindows: boolean, startServices: boolean): Promise<StartupSettings>;
  siteRunning(domain: string): Promise<boolean>;
  setSiteRunning(domain: string, on: boolean): Promise<boolean>;
  duplicateSite(domain: string, name: string): Promise<CopiedSite>;
  listBlueprints(): Promise<Blueprint[]>;
  saveBlueprint(domain: string, title: string): Promise<Blueprint>;
  removeBlueprint(id: string): Promise<Blueprint[]>;
  siteFromBlueprint(id: string, name: string, folder: string): Promise<CopiedSite>;
  changeSiteAddress(domain: string, name: string): Promise<CopiedSite>;
  /** Backs up the site, then empties its WordPress database; returns the backup's file name. */
  resetWordpress(domain: string): Promise<string>;
  applyProjectFile(domain: string): Promise<string[]>;
  saveProjectFile(domain: string): Promise<ProjectFileView>;
  doctorCheck(): Promise<DoctorCheck[]>;
  aiApps(): Promise<AiApp[]>;
  addToAiApp(id: string): Promise<AiApp>;
  removeFromAiApp(id: string): Promise<AiApp>;
  addToAllAiApps(): Promise<AiApp[]>;
  phpSettings(version: string): Promise<PhpSettings>;
  /** Saves one change to the version's php.ini and restarts that PHP. */
  setPhpSetting(version: string, change: PhpChange): Promise<PhpSettings>;
  /** Copies an Xdebug DLL the user downloaded into the version's ext folder. */
  addXdebug(version: string, file: string): Promise<PhpSettings>;
  /** dump() and dd() calls from web pages, newest first. */
  dumpsList(host?: string | null): Promise<Dump[]>;
  dumpsClear(): Promise<void>;
  /** Whether PHP sends dump() and dd() to the Dumps panel. */
  dumpsCatching(): Promise<boolean>;
  dumpsSetCatching(on: boolean): Promise<boolean>;
  /** Runs a fix from a check; returns what was done. */
  doctorFix(id: string): Promise<string>;
  /** Makes a zip for a bug report in Downloads and returns its path. */
  debugBundle(): Promise<string>;
  setSleepSettings(minutes: number, keepDatabases: boolean, keepPhp: boolean): Promise<SleepSettings>;
  terminalStatus(): Promise<TerminalStatus>;
  /** Creates or removes the terminal commands and their PATH entry. */
  setTerminal(on: boolean): Promise<TerminalStatus>;
  /** Fires when a terminal or an AI tool changed the sites. */
  onSitesChanged(handler: () => void): Promise<() => void>;
  waitingApprovals(): Promise<Approval[]>;
  setMcpAskFirst(on: boolean): Promise<McpStatus>;
  /** minutes > 0 also allows the same tool for that long. */
  answerApproval(id: string, allow: boolean, minutes?: number): Promise<void>;
  onApprovals(asked: (a: Approval) => void, closed: (id: string) => void): Promise<() => void>;
  /** What the tray menu asked the window to show (`new-site`, `screen:Sites`), once. */
  takeTrayAction(): Promise<string | null>;
  /** Fires when the tray menu has something for the window to show. */
  onTrayAction(handler: () => void): Promise<() => void>;
  /**
   * Starts a shell for the Terminal tab in `folder` (the home folder when null);
   * returns its number. `window` is the terminal window it starts in, null for the main window.
   */
  consoleOpen(
    folder: string | null,
    label: string | null,
    shell: string | null,
    cols: number,
    rows: number,
    window?: string | null,
  ): Promise<ConsoleOpened>;
  consoleWrite(id: number, data: string): Promise<void>;
  consoleResize(id: number, cols: number, rows: number): Promise<void>;
  consoleClose(id: number): Promise<void>;
  /** The shells the terminal can start, the default first. */
  consoleShells(): Promise<ShellChoice[]>;
  /** The terminals still running, for a window opened again. */
  consoleList(): Promise<ConsoleInfo[]>;
  /** What a terminal printed so far (its last 2 MB). */
  consoleHistory(id: number): Promise<{ text: string; seq: number }>;
  /** The program the terminal's shell is running, if any. */
  consoleBusy(id: number): Promise<string | null>;
  /** Moves a terminal into the terminal window `window`, or back to the main window when null. */
  consolePlace(id: number, window: string | null): Promise<void>;
  /** Shows the terminal window `window`, making it when it isn't open. */
  consoleWindow(window: string, title: string): Promise<void>;
  /** A terminal tab let go of outside its window: it joins the window under the pointer, or a new one opens there. */
  consoleDrop(id: number, title: string): Promise<void>;
  /** Opens an http(s) address in the browser. */
  openLink(url: string): Promise<void>;
  onConsoleOutput(handler: (id: number, data: string, seq: number) => void): Promise<() => void>;
  onConsoleExit(handler: (id: number) => void): Promise<() => void>;
  /** A terminal moved to another window (or back to the main window), or started in a terminal window. */
  onConsolePlaced(handler: (info: ConsoleInfo) => void): Promise<() => void>;
  /** A terminal was closed, from whichever window. */
  onConsoleClosed(handler: (id: number) => void): Promise<() => void>;
  updateStatus(): Promise<UpdateStatus>;
  checkForUpdate(): Promise<UpdateStatus>;
  /** Stops every service, installs the update and restarts Stackyard. */
  installUpdate(): Promise<void>;
  /** The person has seen what this version brought. */
  seenWhatsNew(): Promise<UpdateStatus>;
  setBetaUpdates(on: boolean): Promise<UpdateStatus>;
  /** Installs the version that ran before the last update, then restarts. */
  rollBackUpdate(): Promise<void>;
  onUpdateAvailable(handler: (s: UpdateStatus) => void): Promise<() => void>;
  onUpdateProgress(handler: (p: UpdateProgress) => void): Promise<() => void>;
  listLogs(): Promise<LogFile[]>;
  /** The last `lines` lines when `from` is null, else what was written since `from`. */
  readLog(id: string, from: number | null, lines: number): Promise<LogChunk>;
  /** Empties every log; returns how many were cleared. */
  clearLogs(): Promise<number>;
  /** Empties one log; false when it had nothing in it yet. */
  clearLog(id: string): Promise<boolean>;
  /** The servers the Databases screen can switch between. */
  dbServers(): Promise<DbKind[]>;
  dbServer(server?: DbKind): Promise<DbServerStatus>;
  dbList(server?: DbKind): Promise<Database[]>;
  dbCreate(name: string, server?: DbKind): Promise<Database[]>;
  dbCreateWithLogin(name: string, server?: DbKind): Promise<DbLogin>;
  /** The query box: only reads unless changes is on; then all statements or none. */
  dbRun(database: string | null, sql: string, changes: boolean, server?: DbKind): Promise<ResultSet[]>;
  dbExportCsv(database: string, table: string, dest: string, server?: DbKind): Promise<number>;
  dbImportCsv(database: string, table: string, file: string, server?: DbKind): Promise<number>;
  /** Adds a nightly backup task; returns its name. */
  dbScheduleBackup(database: string, server?: DbKind): Promise<string>;
  dbDrop(name: string, server?: DbKind): Promise<Database[]>;
  dbTables(database: string, server?: DbKind): Promise<DbTable[]>;
  dbBrowse(database: string, table: string, offset: number, limit: number, server?: DbKind): Promise<ResultSet>;
  dbQuery(database: string | null, sql: string, server?: DbKind): Promise<ResultSet[]>;
  dbBackup(database: string, server?: DbKind): Promise<DbBackup[]>;
  dbBackups(): Promise<DbBackup[]>;
  dbRestore(database: string, file: string, into: string | null, server?: DbKind): Promise<Database[]>;
  dbRemoveBackup(database: string, file: string): Promise<DbBackup[]>;
  /** Opens the folder a database's backups are in. */
  openDbBackups(database: string): Promise<void>;
  mcpStatus(): Promise<McpStatus>;
  setMcpTool(name: string, allowed: boolean): Promise<McpStatus>;
  listTasks(): Promise<Task[]>;
  addTask(task: TaskInput): Promise<Task[]>;
  updateTask(id: string, task: TaskInput): Promise<Task[]>;
  setTaskEnabled(id: string, enabled: boolean): Promise<Task[]>;
  removeTask(id: string): Promise<Task[]>;
  runTask(id: string): Promise<Task[]>;
  stopTask(id: string): Promise<Task[]>;
  /** Rejects with why when the schedule is not valid. */
  previewSchedule(schedule: string): Promise<SchedulePreview>;
  taskLog(id: string): Promise<string[]>;
  cleanupScan(): Promise<CleanupReport>;
  cleanupRun(ids: string[]): Promise<CleanupOutcome>;
  remoteConnections(site: string): Promise<RemoteConnections>;
  /** Adds a connection when `id` is null, else changes it. */
  remoteSave(id: string | null, input: RemoteInput): Promise<RemoteConnections>;
  remoteRemove(id: string): Promise<RemoteConnections>;
  /** Trusts a certificate or server key; null forgets the trusted one. */
  remoteTrust(id: string, fingerprint: string | null): Promise<RemoteConnections>;
  remoteTest(id: string): Promise<RemoteTest>;
  /** Connects step by step and says where it stops and what to try. */
  remoteCheck(id: string): Promise<ConnectionReport>;
  remoteBrowse(id: string, dir: string | null): Promise<RemoteListing>;
  /** What would be transferred; `paths` limits it to picked files and folders. */
  remotePlan(
    id: string,
    direction: TransferDirection,
    compare: TransferCompare,
    del: boolean,
    paths: string[] | null,
  ): Promise<TransferPlan>;
  remoteRun(id: string, files: PlannedFile[]): Promise<TransferOutcome>;
  /** Uploads that can be undone, newest first. */
  remoteBackups(id: string): Promise<RemoteBackup[]>;
  /** Puts the server back as it was before that upload. */
  remoteUndo(id: string, backup: string): Promise<TransferOutcome>;
  remoteForgetBackup(id: string, backup: string): Promise<RemoteBackup[]>;
  /** The ignore list, with a site's own entries when `site` is given. */
  uploadIgnore(site: string | null): Promise<UploadIgnore>;
  /** Changes the list for every site; null puts the defaults back. */
  setUploadIgnore(list: string[] | null, site: string | null): Promise<UploadIgnore>;
  setSiteUploadIgnore(site: string, list: string[]): Promise<UploadIgnore>;
  /** The lines of the site's .gitignore the ignore list can use. */
  siteGitignore(site: string): Promise<string[]>;
  remoteStop(id: string): Promise<void>;
  /** Files saved in the site folder since the last call; the first call only looks. Ignored files never show. */
  remoteWatchCheck(id: string): Promise<WatchCheck>;
  remoteWatchStop(id: string): Promise<void>;
  remoteLocalFolder(id: string): Promise<string>;
  /** One folder of the site's files; `dir` is relative to the connection's local folder. */
  remoteLocalList(id: string, dir: string): Promise<RemoteEntry[]>;
  /** One file's text on both sides, for a line-by-line compare. */
  remoteCompareFile(id: string, path: string): Promise<FileCompare>;
  onRemoteProgress(handler: (p: RemoteProgress) => void): Promise<() => void>;
  /** Opens the system's file picker; empty when cancelled. */
  pickFiles(title: string, start?: string, multiple?: boolean): Promise<string[]>;
  /** Opens the system's save dialog; null when cancelled. */
  pickSaveFile(title: string, name: string): Promise<string | null>;
  /** A picture of the site's home page as a data: URL; null when there is none. */
  siteThumbnail(domain: string, refresh: boolean): Promise<string | null>;
  siteDatabase(domain: string): Promise<SiteDb | null>;
  /** Every site's database by domain, in one request (sites without one are left out). */
  siteDatabases(): Promise<Record<string, SiteDb>>;
  /** The site's size as last measured; null until it is measured. */
  siteSize(domain: string): Promise<SiteSize | null>;
  /** Every site's size as last measured, by domain. */
  siteSizes(): Promise<Record<string, SiteSize>>;
  /** Measures the site's files and database now. */
  measureSiteSize(domain: string): Promise<SiteSize>;
  /** PHP settings in a copied site that name the live server's folders, and other leftovers. */
  siteLivePaths(domain: string): Promise<LivePathsReport>;
  /** PHP sites whose settings name folders only their live server has. */
  sitesNeedingLivePathsFix(): Promise<string[]>;
  /** Asks the site's PHP for the home page, to catch errors PHP only puts in the page. */
  checkSitePage(domain: string): Promise<PageCheck>;
  /** Switches off live-server paths (keeping `.live` copies), restarts the site's PHP, checks the home page. */
  fixLivePaths(domain: string): Promise<LivePathsFixed>;
  /** Puts back the files the fix changed. */
  undoLivePaths(domain: string): Promise<LivePathsUndone>;
  startSiteDatabase(domain: string): Promise<SiteDb | null>;
  setSiteDatabaseAutostart(domain: string, on: boolean): Promise<SiteDb | null>;
  siteSettings(domain: string): Promise<SiteSettingsInfo>;
  saveSiteSettings(domain: string, tld: string, https: boolean, settings: SiteSettings): Promise<{ sites: Site[]; domain: string }>;
  siteBackups(domain: string): Promise<SiteBackup[]>;
  backupSite(domain: string): Promise<Packed>;
  onSitePackProgress(handler: (p: PackProgress) => void): Promise<() => void>;
  /** Puts a backup back; the site as it is now is backed up first. */
  restoreSite(domain: string, file: string): Promise<Packed>;
  removeSiteBackup(domain: string, file: string): Promise<SiteBackup[]>;
  openSiteBackups(domain: string): Promise<void>;
  /** Opens the site's own folder in the file manager. */
  openSiteFolder(domain: string): Promise<void>;
  /** A WordPress theme or plugin project's version and zips. */
  wpPackage(domain: string): Promise<WpPackage>;
  /** Sets the version in its header (and readme.txt's Stable tag). */
  wpPackageSetVersion(domain: string, version: string): Promise<WpPackage>;
  /** Packs it into a zip WordPress installs from. */
  wpPackageBuild(domain: string): Promise<WpBuilt>;
  /** Opens the folder built zips go in. */
  openWpBuilds(domain: string): Promise<void>;
  /** Removes the WordPress Stackyard made for a theme or plugin before. */
  wpRemoveOldWordPress(domain: string): Promise<WpPackage>;
  /** Points an added site at another folder; its settings stay. */
  changeSiteFolder(domain: string, path: string): Promise<Site[]>;
  /** Moves an added site's folder into `into` (e.g. on another drive) and points the site there. */
  moveSite(domain: string, into: string): Promise<MovedSite>;
  onSiteMoveProgress(handler: (p: SiteMoveProgress) => void): Promise<() => void>;
  /** Opens the site's folder in the code editor picked in Settings. */
  openSiteInEditor(domain: string): Promise<void>;
  codeEditors(): Promise<CodeEditors>;
  /** Picks the editor; null goes back to the default (VS Code). */
  setCodeEditor(id: string | null): Promise<CodeEditors>;
  exportSite(domain: string, dest: string): Promise<Packed>;
  inspectSiteFile(path: string): Promise<SiteFile>;
  importSite(path: string, name: string | null, folder: string | null): Promise<{ sites: Site[]; domain: string; warning: string | null }>;
  shareStatus(): Promise<ShareStatus>;
  shareInstall(): Promise<ShareStatus>;
  shareUninstall(): Promise<ShareStatus>;
  /** Makes a public link (downloading cloudflared first if needed) and waits for its address. */
  shareStart(domain: string, options?: ShareOptions): Promise<ShareLink>;
  onShareProgress(handler: (p: ShareProgress) => void): Promise<() => void>;
  shareStop(domain: string): Promise<ShareStatus>;
  shareVisits(domain: string): Promise<ShareVisit[]>;
  shareVisitsClear(domain: string): Promise<void>;
  shareVisitReplay(domain: string, id: string): Promise<WebhookReply>;
  openShareLink(domain: string): Promise<void>;
  gitStatus(site: string): Promise<GitStatus>;
  gitHistory(site: string, limit: number): Promise<GitHistory>;
  gitSwitch(site: string, branch: string): Promise<GitStatus>;
  gitCreateBranch(site: string, branch: string): Promise<GitStatus>;
  /** Downloads Git for Windows into Stackyard's own tools folder. */
  installGit(): Promise<string>;
  gitLink(site: string, url: string): Promise<GitStatus>;
  gitFetch(site: string): Promise<GitStatus>;
  gitPull(site: string): Promise<GitStatus>;
  gitPush(site: string): Promise<GitStatus>;
  gitCommit(site: string, message: string, name: string | null, email: string | null): Promise<GitStatus>;
}

const tauriApi: Api = {
  listRuntimes: () => invoke("list_runtimes"),
  installRuntime: (kind, version) => invoke("install_runtime", { kind, version }),
  uninstallRuntime: (kind, version) => invoke("uninstall_runtime", { kind, version }),
  setDefaultRuntime: (kind, version) => invoke("set_default_runtime", { kind, version }),
  onInstallProgress: (handler) => listen<InstallProgress>("runtime-progress", (e) => handler(e.payload)),
  listServices: () => invoke("list_services"),
  installService: (id) => invoke("install_service", { id }),
  uninstallService: (id) => invoke("uninstall_service", { id }),
  startService: (id) => invoke("start_service", { id }),
  startAllServices: () => invoke("start_all_services"),
  stopService: (id) => invoke("stop_service", { id }),
  serviceLog: (id) => invoke("service_log", { id }),
  openLocalPage: (url) => invoke("open_local_page", { url }),
  onServiceProgress: (handler) => listen<ServiceProgress>("service-progress", (e) => handler(e.payload)),
  getTld: () => invoke("get_tld"),
  setTld: (value) => invoke("set_tld", { value }),
  languageFiles: () => invoke("language_files"),
  openLanguagesFolder: () => invoke("open_languages_folder"),
  interfaceSettings: () => invoke("interface_settings"),
  saveInterfaceSettings: (values) => invoke("save_interface_settings", { values }),
  keybindings: () => invoke("keybindings"),
  saveKeybindings: (values) => invoke("save_keybindings", { values }),
  showInterfaceFile: (file) => invoke("show_interface_file", { file }),
  themeFiles: () => invoke("theme_files"),
  importTheme: (path) => invoke("import_theme", { path }),
  removeTheme: (id) => invoke("remove_theme", { id }),
  openThemesFolder: () => invoke("open_themes_folder"),
  pickThemeFile: async (title) => {
    const picked = await openDialog({
      multiple: false,
      title,
      filters: [{ name: "VS Code theme", extensions: ["json", "jsonc", "vsix"] }],
    });
    return typeof picked === "string" ? picked : null;
  },
  listModules: () => invoke("list_modules"),
  setModule: (id, enabled) => invoke("set_module", { id, enabled }),
  listSites: () => invoke("list_sites"),
  siteLayout: () => invoke("site_layout"),
  setSiteLayout: (items) => invoke("set_site_layout", { items }),
  setSiteVersion: (domain, kind, version) => invoke("set_site_version", { domain, kind, version }),
  phpUpgradeCheck: (domain, version) => invoke("php_upgrade_check", { domain, version }),
  addSite: (site) => invoke("add_site", site),
  addProject: (project) => invoke("add_project", project),
  setProjectKind: (domain, kind) => invoke("set_project_kind", { domain, kind }),
  setSiteCategory: (domain, category) => invoke("set_site_category", { domain, category }),
  listStarters: () => invoke("list_starters"),
  pickImages: async (start) => {
    const picked = await openDialog({
      multiple: true,
      title: "Select images",
      defaultPath: start || undefined,
      filters: [{ name: "Images", extensions: ["jpg", "jpeg", "png"] }],
    });
    return Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
  },
  findImages: (paths) => invoke("find_images", { paths }),
  optimizeImages: (paths, options) => invoke("optimize_images", { paths, options }),
  onImagesProgress: (handler) => listen<ImagesProgress>("images-progress", (e) => handler(e.payload)),
  pickVideos: async (start) => {
    const picked = await openDialog({
      multiple: true,
      title: "Select videos",
      defaultPath: start || undefined,
      filters: [{ name: "Videos and GIFs", extensions: ["mp4", "m4v", "mov", "webm", "mkv", "avi", "gif"] }],
    });
    return Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
  },
  aiTools: () => invoke("ai_tools"),
  notify: (title, body) => invoke("notify", { title, body }),
  aiSpend: (days) => invoke("ai_spend", { days }),
  checkAiTools: () => invoke("ai_tools_check"),
  installAiTool: (id) => invoke("ai_tool_install", { id }),
  removeAiTool: (id) => invoke("ai_tool_remove", { id }),
  openAiTool: (id, folder) => invoke("ai_tool_open", { id, folder }),
  openAiToolDocs: (id) => invoke("ai_tool_docs", { id }),
  onAiProgress: (handler) => listen<AiProgress>("ai-progress", (e) => handler(e.payload)),
  ffmpegStatus: () => invoke("videos_status"),
  installFfmpeg: () => invoke("videos_install_ffmpeg"),
  removeFfmpeg: () => invoke("videos_remove_ffmpeg"),
  onFfmpegProgress: (handler) => listen<FfmpegProgress>("ffmpeg-progress", (e) => handler(e.payload)),
  findVideos: (paths) => invoke("find_videos", { paths }),
  optimizeVideos: (paths, options) => invoke("optimize_videos", { paths, options }),
  stopVideos: () => invoke("stop_videos"),
  onVideosProgress: (handler) => listen<VideosProgress>("videos-progress", (e) => handler(e.payload)),
  onDrop: (handler) =>
    getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "drop") handler(e.payload.paths);
    }),
  onDragHover: (handler) =>
    getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "enter") handler(true);
      else if (e.payload.type === "leave" || e.payload.type === "drop") handler(false);
    }),
  addStarterSite: (site) => invoke("add_starter_site", site),
  onStarterProgress: (handler) => listen<StarterProgress>("starter-progress", (e) => handler(e.payload)),
  removeSite: (name, deleteFiles = false, everything = false) => invoke("remove_site", { name, deleteFiles, everything }),
  siteRemoveExtras: (name) => invoke("site_remove_extras", { name }),
  listParked: () => invoke("list_parked"),
  sitesFolder: () => invoke("sites_folder"),
  setSitesFolder: (path) => invoke("set_sites_folder", { path }),
  pickFolder: async (title, start) => {
    const picked = await openDialog({ directory: true, multiple: false, title, defaultPath: start || undefined });
    return typeof picked === "string" ? picked : null;
  },
  phpMyAdminStatus: () => invoke("phpmyadmin_status"),
  installPhpMyAdmin: () => invoke("phpmyadmin_install"),
  uninstallPhpMyAdmin: () => invoke("phpmyadmin_uninstall"),
  openPhpMyAdmin: () => invoke("phpmyadmin_open"),
  setupStatus: () => invoke("setup_status"),
  setupChoose: (home, sitesFolder, install) => invoke("setup_choose", { home, sitesFolder, install }),
  setupApply: () => invoke("setup_apply"),
  dataFolder: () => invoke("data_folder"),
  moveDataFolder: (folder) => invoke("move_data_folder", { folder }),
  setupFinish: () => invoke("setup_finish"),
  parkFolder: (path) => invoke("park_folder", { path }),
  unparkFolder: (path) => invoke("unpark_folder", { path }),
  systemStatus: () => invoke("system_status"),
  runSystemSetup: () => invoke("run_system_setup"),
  defenderStatus: () => invoke("defender_status"),
  markDefenderExclusionsAdded: () => invoke("mark_defender_exclusions_added"),
  sleepSettings: () => invoke("sleep_settings"),
  siteWorkers: (domain) => invoke("site_workers", { domain }),
  saveSiteWorkers: (domain, workers) => invoke("save_site_workers", { domain, workers }),
  workerAction: (domain, name, action) => invoke("worker_action", { domain, name, action }),
  workerLog: (domain, name) => invoke("worker_log", { domain, name }),
  previewWatch: (domain, on) => invoke("preview_watch", { domain, on }),
  onSiteFilesChanged: (handler) => listen<string>("site-files-changed", (e) => handler(e.payload)),
  siteCheck: (domain) => invoke("pro_site_check", { domain }),
  siteExportStatic: (domain, dest) => invoke("pro_site_export_static", { domain, dest }),
  agentsWrite: (domain) => invoke("agents_write", { domain }),
  aiRules: () => invoke("ai_rules"),
  remoteStatus: () => invoke("remote_status"),
  remoteSet: (on) => invoke("remote_set", { on }),
  remoteCode: (kind) => invoke("remote_code", { kind }),
  remoteTokens: () => invoke("remote_tokens"),
  remoteRevoke: (id) => invoke("remote_revoke", { id }),
  agentStates: (list) => invoke("agent_states", { list }),
  aiModels: () => invoke("ai_models"),
  aiModelPull: (name) => invoke("ai_model_pull", { name }),
  aiModelRemove: (name) => invoke("ai_model_remove", { name }),
  onAiModelProgress: (handler) => listen<AiModelProgress>("ai-model-progress", (e) => handler(e.payload)),
  updateAllCheck: () => invoke("update_all_check"),
  updateAllRun: (items) => invoke("update_all_run", { items }),
  onUpdateAllProgress: (handler) => listen<UpdateAllProgress>("update-all-progress", (e) => handler(e.payload)),
  aiRulesSave: (text, apply) => invoke("ai_rules_save", { text, apply }),
  previewNotes: (domain) => invoke("preview_notes", { domain }),
  previewNotesSave: (domain, requests) => invoke("preview_notes_save", { domain, requests }),
  onSiteCheckProgress: (handler) => listen<{ site: string; url: string; pages: number }>("site-check-progress", (e) => handler(e.payload)),
  customServices: () => invoke("custom_services"),
  customServiceAction: (id, action) => invoke("custom_service_action", { id, action }),
  customServiceLog: (id) => invoke("custom_service_log", { id }),
  openCustomServicesFolder: () => invoke("open_custom_services_folder"),
  moveInFind: () => invoke("movein_find"),
  moveInBring: (sites) => invoke("movein_bring", { sites }),
  onMoveInProgress: (handler) => listen<string>("movein-progress", (e) => handler(e.payload)),
  workspaceDefaultName: () => invoke("workspace_default_name"),
  exportWorkspace: (dest) => invoke("export_workspace", { dest }),
  inspectWorkspace: (path) => invoke("inspect_workspace", { path }),
  importWorkspace: (path, choice) => invoke("import_workspace", { path, choice }),
  onWorkspaceProgress: (handler) => listen<WorkspaceProgress>("workspace-progress", (e) => handler(e.payload)),
  webhookStatus: () => invoke("webhook_status"),
  webhookSwitch: (on) => invoke("webhook_switch", { on }),
  webhookSetForward: (forward) => invoke("webhook_set_forward", { forward }),
  webhookRequest: (id) => invoke("webhook_request", { id }),
  webhookReplay: (id) => invoke("webhook_replay", { id }),
  webhookClear: () => invoke("webhook_clear"),
  webhookPublic: (on) => invoke("webhook_public", { on }),
  onWebhooksChanged: (handler) => listen("webhooks-changed", () => handler()),
  projectFile: (domain) => invoke("project_file", { domain }),
  htaccessReport: (domain) => invoke("htaccess_report", { domain }),
  phoneLink: (domain) => invoke("phone_link", { domain }),
  setPhoneLink: (domain, on) => invoke("set_phone_link", { domain, on }),
  siteCache: (domain) => invoke("site_cache", { domain }),
  setSiteCache: (domain, on) => invoke("site_cache_set", { domain, on }),
  copiesList: (parent) => invoke("pro_copies_list", { parent }),
  copyOf: (domain) => invoke("pro_copy_of", { domain }),
  copyCreate: (new_) => invoke("pro_copy_create", { new: new_ }),
  copyChanges: (domain) => invoke("pro_copy_changes", { domain }),
  copyMerge: (domain, take) => invoke("pro_copy_merge", { domain, take }),
  copyUndo: (domain, id) => invoke("pro_copy_undo", { domain, id }),
  copyMergeDatabase: (domain) => invoke("pro_copy_merge_database", { domain }),
  copyRemove: (domain) => invoke("pro_copy_remove", { domain }),
  onCopyProgress: (handler) => listen<{ parent: string; message: string }>("copy-progress", (e) => handler(e.payload)),
  serviceUsage: () => invoke("service_usage"),
  startupSettings: () => invoke("startup_settings"),
  setStartupSettings: (withWindows, startServices) => invoke("set_startup_settings", { withWindows, startServices }),
  siteRunning: (domain) => invoke("site_running", { domain }),
  setSiteRunning: (domain, on) => invoke("set_site_running", { domain, on }),
  duplicateSite: (domain, name) => invoke("duplicate_site", { domain, name }),
  listBlueprints: () => invoke("list_blueprints"),
  saveBlueprint: (domain, title) => invoke("save_blueprint", { domain, title }),
  removeBlueprint: (id) => invoke("remove_blueprint", { id }),
  siteFromBlueprint: (id, name, folder) => invoke("site_from_blueprint", { id, name, folder }),
  changeSiteAddress: (domain, name) => invoke("change_site_address", { domain, name }),
  resetWordpress: (domain) => invoke("reset_wordpress", { domain }),
  applyProjectFile: (domain) => invoke("apply_project_file", { domain }),
  saveProjectFile: (domain) => invoke("save_project_file", { domain }),
  doctorCheck: () => invoke("doctor_check"),
  aiApps: () => invoke("ai_apps"),
  addToAiApp: (id) => invoke("add_to_ai_app", { id }),
  removeFromAiApp: (id) => invoke("remove_from_ai_app", { id }),
  addToAllAiApps: () => invoke("add_to_all_ai_apps"),
  phpSettings: (version) => invoke("php_settings", { version }),
  setPhpSetting: (version, change) => invoke("set_php_setting", { version, change }),
  addXdebug: (version, file) => invoke("add_xdebug", { version, file }),
  dumpsList: (host) => invoke("dumps_list", { host: host ?? null }),
  dumpsClear: () => invoke("dumps_clear"),
  dumpsCatching: () => invoke("dumps_catching"),
  dumpsSetCatching: (on) => invoke("dumps_set_catching", { on }),
  doctorFix: (id) => invoke("doctor_fix", { id }),
  debugBundle: () => invoke("debug_bundle"),
  setSleepSettings: (minutes, keepDatabases, keepPhp) => invoke("set_sleep_settings", { minutes, keepDatabases, keepPhp }),
  terminalStatus: () => invoke("terminal_status"),
  setTerminal: (on) => invoke("set_terminal", { on }),
  // An AI tool that ran an app action may have changed sites too.
  onSitesChanged: async (handler) => {
    const a = await listen("sites-changed", () => handler());
    const b = await listen("agent-changed", () => handler());
    return () => {
      a();
      b();
    };
  },
  waitingApprovals: () => invoke("waiting_approvals"),
  setMcpAskFirst: (on) => invoke("set_mcp_ask_first", { on }),
  answerApproval: (id, allow, minutes) => invoke("answer_approval", { id, allow, minutes }),
  onApprovals: async (asked, closed) => {
    const a = await listen<Approval>("approval-asked", (e) => asked(e.payload));
    const c = await listen<string>("approval-closed", (e) => closed(e.payload));
    return () => {
      a();
      c();
    };
  },
  takeTrayAction: () => invoke("take_tray_action"),
  onTrayAction: (handler) => listen("tray-action", () => handler()),
  consoleOpen: (folder, label, shell, cols, rows, window = null) =>
    invoke("console_open", { folder, label, shell, window, cols, rows }),
  consoleWrite: (id, data) => invoke("console_write", { id, data }),
  consoleResize: (id, cols, rows) => invoke("console_resize", { id, cols, rows }),
  consoleClose: (id) => invoke("console_close", { id }),
  consoleShells: () => invoke("console_shells"),
  consoleList: () => invoke("console_list"),
  consoleHistory: (id) => invoke("console_history", { id }),
  consoleBusy: (id) => invoke("console_busy", { id }),
  consolePlace: (id, window) => invoke("console_place", { id, window }),
  consoleWindow: (window, title) => invoke("console_window", { window, title }),
  consoleDrop: (id, title) => invoke("console_drop", { id, title }),
  openLink: (url) => invoke("open_link", { url }),
  // Listened to by this window's label: the backend sends a shell's output
  // only to the windows that show it.
  onConsoleOutput: (handler) =>
    listen<{ id: number; data: string; seq: number }>(
      "console-output",
      (e) => handler(e.payload.id, e.payload.data, e.payload.seq),
      { target: { kind: "AnyLabel", label: getCurrentWebview().label } },
    ),
  onConsoleExit: (handler) => listen<{ id: number }>("console-exit", (e) => handler(e.payload.id)),
  onConsolePlaced: (handler) => listen<ConsoleInfo>("console-placed", (e) => handler(e.payload)),
  onConsoleClosed: (handler) => listen<{ id: number }>("console-closed", (e) => handler(e.payload.id)),
  updateStatus: () => invoke("update_status"),
  checkForUpdate: () => invoke("check_for_update"),
  installUpdate: () => invoke("install_update"),
  seenWhatsNew: () => invoke("seen_whats_new"),
  setBetaUpdates: (on) => invoke("set_beta_updates", { on }),
  rollBackUpdate: () => invoke("roll_back_update"),
  onUpdateAvailable: (handler) => listen<UpdateStatus>("update-available", (e) => handler(e.payload)),
  onUpdateProgress: (handler) => listen<UpdateProgress>("update-progress", (e) => handler(e.payload)),
  listLogs: () => invoke("list_logs"),
  readLog: (id, from, lines) => invoke("read_log", { id, from, lines }),
  clearLogs: () => invoke("clear_logs"),
  clearLog: (id) => invoke("clear_log", { id }),
  dbServers: () => invoke("db_servers"),
  dbServer: (server) => invoke("db_server", { server }),
  dbList: (server) => invoke("db_list", { server }),
  dbCreate: (name, server) => invoke("db_create", { name, server }),
  dbCreateWithLogin: (name, server) => invoke("db_create_with_login", { name, server }),
  dbRun: (database, sql, changes, server) => invoke("db_run", { database, sql, changes, server }),
  dbExportCsv: (database, table, dest, server) => invoke("db_export_csv", { database, table, dest, server }),
  dbImportCsv: (database, table, file, server) => invoke("db_import_csv", { database, table, file, server }),
  dbScheduleBackup: (database, server) => invoke("db_schedule_backup", { database, server }),
  dbDrop: (name, server) => invoke("db_drop", { name, server }),
  dbTables: (database, server) => invoke("db_tables", { database, server }),
  dbBrowse: (database, table, offset, limit, server) => invoke("db_browse", { database, table, offset, limit, server }),
  dbQuery: (database, sql, server) => invoke("db_query", { database, sql, server }),
  dbBackup: (database, server) => invoke("db_backup", { database, server }),
  dbBackups: () => invoke("db_backups"),
  dbRestore: (database, file, into, server) => invoke("db_restore", { database, file, into, server }),
  dbRemoveBackup: (database, file) => invoke("db_remove_backup", { database, file }),
  openDbBackups: (database) => invoke("open_db_backups", { database }),
  cleanupScan: () => invoke("cleanup_scan"),
  cleanupRun: (ids) => invoke("cleanup_run", { ids }),
  mcpStatus: () => invoke("mcp_status"),
  setMcpTool: (name, allowed) => invoke("set_mcp_tool", { name, allowed }),
  listTasks: () => invoke("list_tasks"),
  addTask: (task) => invoke("add_task", { task }),
  updateTask: (id, task) => invoke("update_task", { id, task }),
  setTaskEnabled: (id, enabled) => invoke("set_task_enabled", { id, enabled }),
  removeTask: (id) => invoke("remove_task", { id }),
  runTask: (id) => invoke("run_task", { id }),
  stopTask: (id) => invoke("stop_task", { id }),
  previewSchedule: (schedule) => invoke("preview_schedule", { schedule }),
  taskLog: (id) => invoke("task_log", { id }),
  remoteConnections: (site) => invoke("remote_connections", { site }),
  remoteSave: (id, input) => invoke("remote_save", { id, input }),
  remoteRemove: (id) => invoke("remote_remove", { id }),
  remoteTrust: (id, fingerprint) => invoke("remote_trust", { id, fingerprint }),
  remoteTest: (id) => invoke("remote_test", { id }),
  remoteCheck: (id) => invoke("remote_check", { id }),
  remoteBrowse: (id, dir) => invoke("remote_browse", { id, dir }),
  remotePlan: (id, direction, compare, del, paths) =>
    invoke("remote_plan", { id, direction, compare, delete: del, paths }),
  remoteRun: (id, files) => invoke("remote_run", { id, files }),
  remoteBackups: (id) => invoke("remote_backups", { id }),
  remoteUndo: (id, backup) => invoke("remote_undo", { id, backup }),
  remoteForgetBackup: (id, backup) => invoke("remote_forget_backup", { id, backup }),
  uploadIgnore: (site) => invoke("upload_ignore", { site }),
  setUploadIgnore: (list, site) => invoke("set_upload_ignore", { list, site }),
  setSiteUploadIgnore: (site, list) => invoke("set_site_upload_ignore", { site, list }),
  siteGitignore: (site) => invoke("site_gitignore", { site }),
  remoteStop: (id) => invoke("remote_stop", { id }),
  remoteLocalFolder: (id) => invoke("remote_local_folder", { id }),
  remoteLocalList: (id, dir) => invoke("remote_local_list", { id, dir }),
  remoteWatchCheck: (id) => invoke("remote_watch_check", { id }),
  remoteWatchStop: (id) => invoke("remote_watch_stop", { id }),
  remoteCompareFile: (id, path) => invoke("remote_compare_file", { id, path }),
  onRemoteProgress: (handler) => listen<RemoteProgress>("remote-progress", (e) => handler(e.payload)),
  pickFiles: async (title, start, multiple = true) => {
    const picked = await openDialog({ directory: false, multiple, title, defaultPath: start || undefined });
    if (picked === null) return [];
    return Array.isArray(picked) ? picked : [picked];
  },
  pickSaveFile: async (title, name) =>
    saveDialog({ title, defaultPath: name, filters: [{ name: "Stackyard site", extensions: ["zip"] }] }),
  siteThumbnail: (domain, refresh) => invoke("site_thumbnail", { domain, refresh }),
  siteDatabase: (domain) => invoke("site_database", { domain }),
  siteDatabases: () => invoke("site_databases"),
  siteSize: (domain) => invoke("site_size", { domain }),
  siteSizes: () => invoke("site_sizes"),
  measureSiteSize: (domain) => invoke("measure_site_size", { domain }),
  siteLivePaths: (domain) => invoke("site_live_paths", { domain }),
  sitesNeedingLivePathsFix: () => invoke("sites_needing_live_paths_fix"),
  checkSitePage: (domain) => invoke("check_site_page", { domain }),
  fixLivePaths: (domain) => invoke("fix_live_paths", { domain }),
  undoLivePaths: (domain) => invoke("undo_live_paths", { domain }),
  startSiteDatabase: (domain) => invoke("start_site_database", { domain }),
  setSiteDatabaseAutostart: (domain, on) => invoke("set_site_database_autostart", { domain, on }),
  siteSettings: (domain) => invoke("site_settings", { domain }),
  saveSiteSettings: (domain, tld, https, settings) => invoke("save_site_settings", { domain, tld, https, settings }),
  siteBackups: (domain) => invoke("site_backups", { domain }),
  backupSite: (domain) => invoke("backup_site", { domain }),
  onSitePackProgress: (handler) => listen<PackProgress>("site-pack-progress", (e) => handler(e.payload)),
  restoreSite: (domain, file) => invoke("restore_site", { domain, file }),
  removeSiteBackup: (domain, file) => invoke("remove_site_backup", { domain, file }),
  openSiteBackups: (domain) => invoke("open_site_backups", { domain }),
  openSiteFolder: (domain) => invoke("open_site_folder", { domain }),
  wpPackage: (domain) => invoke("wp_package", { domain }),
  wpPackageSetVersion: (domain, version) => invoke("wp_package_set_version", { domain, version }),
  wpPackageBuild: (domain) => invoke("wp_package_build", { domain }),
  openWpBuilds: (domain: string) => invoke("open_wp_builds", { domain }),
  wpRemoveOldWordPress: (domain) => invoke("wp_remove_old_wordpress", { domain }),
  changeSiteFolder: (domain, path) => invoke("change_site_folder", { domain, path }),
  moveSite: (domain, into) => invoke("move_site", { domain, into }),
  onSiteMoveProgress: (handler) => listen<SiteMoveProgress>("site-move-progress", (e) => handler(e.payload)),
  openSiteInEditor: (domain) => invoke("open_site_in_editor", { domain }),
  codeEditors: () => invoke("code_editors"),
  setCodeEditor: (id) => invoke("set_code_editor", { id }),
  exportSite: (domain, dest) => invoke("export_site", { domain, dest }),
  inspectSiteFile: (path) => invoke("inspect_site_file", { path }),
  importSite: (path, name, folder) => invoke("import_site", { path, name, folder }),
  shareStatus: () => invoke("share_status"),
  shareInstall: () => invoke("share_install"),
  shareUninstall: () => invoke("share_uninstall"),
  shareStart: (domain, options) => invoke("share_start", { domain, options }),
  shareVisits: (domain) => invoke("share_visits", { domain }),
  shareVisitsClear: (domain) => invoke("share_visits_clear", { domain }),
  shareVisitReplay: (domain, id) => invoke("share_visit_replay", { domain, id }),
  onShareProgress: (handler) => listen<ShareProgress>("share-progress", (e) => handler(e.payload)),
  shareStop: (domain) => invoke("share_stop", { domain }),
  openShareLink: (domain) => invoke("open_share_link", { domain }),
  gitStatus: (site) => invoke("git_status", { site }),
  gitHistory: (site, limit) => invoke("git_history", { site, limit }),
  gitSwitch: (site, branch) => invoke("git_switch", { site, branch }),
  gitCreateBranch: (site, branch) => invoke("git_create_branch", { site, branch }),
  installGit: () => invoke("install_git"),
  gitLink: (site, url) => invoke("git_link", { site, url }),
  gitFetch: (site) => invoke("git_fetch", { site }),
  gitPull: (site) => invoke("git_pull", { site }),
  gitPush: (site) => invoke("git_push", { site }),
  gitCommit: (site, message, name, email) => invoke("git_commit", { site, message, name, email }),
};

// The preview stand-in is its own chunk, so the app never downloads or parses it.
export const api: Api = isTauri() ? tauriApi : (await import("./previewApi")).browserApi();

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}

/** A check that stops after login, as when a host turns SSH off for a user (browser preview). */
