// The in-memory stand-in for the Tauri commands, used when the screens
// run in a plain browser (`npm run dev`, screenshots). The app never
// loads this file.

import type { ConsoleInfo, AiApp, AiProgress, AiTool, Api, Blueprint, CleanupItem, CodeEditor, CodeEditors, CopyInfo, CustomService, Database, DbBackup, DefenderExclusions, DefenderStatus, DoctorCheck, Dump, FfmpegProgress, FfmpegStatus, GitCommit, GitStatus, ImageFormat, ImageResult, ImagesProgress, InstallProgress, InterfaceFile, InterfaceFileName, McpStatus, McpTool, Module, PackProgress, PhoneLink, PhpMyAdminStatus, PhpSettings, PlannedFile, PreviewNotes, PreviewRequest, ProjectFileView, RemoteBackup, RemoteConnection, RemoteEntry, RemoteProgress, RuntimeFamily, RuntimeKind, RuntimeVersion, SchedulePreview, Service, ServiceProgress, ShareLink, ShareProgress, ShareStatus, Site, SiteBackup, SiteCache, SiteDb, SiteMoveProgress, SiteSettings, SiteSize, SiteVersion, SiteWorkers, SleepSettings, Starter, StarterProgress, StartupSettings, SystemStatus, Task, TaskInput, TaskRun, TerminalStatus, ThemeFiles, UpdateStatus, UploadIgnore, VideoFormat, VideoResult, VideosProgress, WebhookStatus, Worker, WorkerView, WorkspaceContents } from "./api";
import { arrange, flatten, type SiteItem } from "./siteGroups";
import { previewCheck, inWordPress } from "./previewHelpers";
import { mockQr } from "./theme";

let consoleCount = 0;
const consoleLine: Record<number, string> = {};
const consolePrompt: Record<number, string> = {};
const consoleOut = new Set<(id: number, data: string, seq: number) => void>();
let consoleSeq = 0;
const consoleSend = (id: number, data: string) => {
  consoleSeq += 1;
  consoleOut.forEach((h) => h(id, data, consoleSeq));
};
// The terminals and the windows they are in. A page opened as a terminal
// window (?terminals=…) starts with two shells in it, to show its tabs.
const consoles = new Map<number, ConsoleInfo>();
const placedHandlers = new Set<(info: ConsoleInfo) => void>();
const closedHandlers = new Set<(id: number) => void>();
const previewWindow = new URLSearchParams(location.search).get("terminals");
if (previewWindow) {
  for (const label of ["blog.stack", null]) {
    const id = ++consoleCount;
    consoles.set(id, { id, folder: null, label, shell: "powershell", window: previewWindow });
  }
}

export function browserApi(): Api {
  const cached = new Set<string>();
  const cacheOf = (domain: string): SiteCache => {
    const prefix = domain.replace(/[^a-z0-9]/gi, "_") + ":";
    return {
      kind: domain.startsWith("blog") || domain.startsWith("shop") ? "wordpress" : domain.startsWith("api") ? "laravel" : "other",
      on: cached.has(domain),
      prefix,
      lines: ["REDIS_URL=redis://127.0.0.1:6379", "REDIS_HOST=127.0.0.1", "REDIS_PORT=6379", `REDIS_PREFIX=${prefix}`],
      redis_installed: true,
      redis_running: cached.size > 0,
      port: 6379,
    };
  };
  let copies: CopyInfo[] = [];
  const agentConsoles = new Set<number>();
  const family = (kind: RuntimeKind, name: string, versions: string[], available: boolean): RuntimeFamily => ({
    kind,
    name,
    available,
    versions: versions.map((version) => ({ version, installed: null, default: false, installing: false })),
  });
  let runtimes: RuntimeFamily[] = [
    family("php", "PHP", ["8.5", "8.4", "8.3", "8.2", "8.1", "8.0", "7.4"], true),
    family("node", "Node.js", ["26", "24", "22", "20"], true),
    family("python", "Python", ["3.15", "3.14", "3.13", "3.12", "3.11"], true),
    family("go", "Go", ["1.27", "1.26", "1.25"], true),
    family("java", "Java", ["25", "21", "17", "11"], true),
    family("bun", "Bun", ["1"], true),
    family("deno", "Deno", ["2"], true),
    family("dotnet", ".NET", ["10", "9", "8"], true),
  ];
  // Sample state so previews show both installed and missing versions.
  runtimes[0].versions[1] = { version: "8.4", installed: "8.4.26", default: true, installing: false };
  runtimes[1].versions[2] = { version: "22", installed: "22.23.3", default: true, installing: false };
  const progressHandlers = new Set<(p: InstallProgress) => void>();
  const updateVersion = (kind: RuntimeKind, version: string, change: (v: RuntimeVersion) => RuntimeVersion) => {
    runtimes = runtimes.map((f) =>
      f.kind !== kind ? f : { ...f, versions: f.versions.map((v) => (v.version === version ? change(v) : v)) },
    );
  };
  const fixDefault = (kind: RuntimeKind) => {
    const f = runtimes.find((r) => r.kind === kind)!;
    if (f.versions.some((v) => v.default && v.installed)) return;
    const newest = f.versions.find((v) => v.installed);
    runtimes = runtimes.map((r) =>
      r.kind !== kind ? r : { ...r, versions: r.versions.map((v) => ({ ...v, default: v === newest })) },
    );
  };
  const service = (
    id: string,
    name: string,
    version: string,
    ports: number[],
    role: string,
    web: string | null,
    installed: string | null,
    connect: string | null = null,
  ): Service => ({ id, name, version, ports, role, web, connect, installed, installing: false, state: "stopped" });
  let services: Service[] = [
    service("caddy", "Caddy", "2", [80, 443], "Web server", "http://localhost", "2.10.2"),
    service("mysql", "MySQL", "8.4", [3306], "Database", null, "8.4.6", "mysql://root@127.0.0.1:3306"),
    service("mariadb", "MariaDB", "11.8", [3306], "Database", null, null, "mysql://root@127.0.0.1:3306"),
    service("postgres", "PostgreSQL", "18", [5432], "Database", null, "18.0", "postgresql://postgres@127.0.0.1:5432"),
    service("redis", "Redis", "8", [6379], "Cache and queues", null, null, "redis://127.0.0.1:6379"),
    service("mailpit", "Mailpit", "1", [1025, 8025], "Mail catcher", "http://127.0.0.1:8025", null, "smtp://127.0.0.1:1025"),
    service("meilisearch", "Meilisearch", "1", [7700], "Search engine", "http://127.0.0.1:7700", null, "http://127.0.0.1:7700"),
    service("mongodb", "MongoDB", "9.0", [27017], "Document database", null, null, "mongodb://127.0.0.1:27017"),
    service(
      "seaweedfs",
      "SeaweedFS",
      "4",
      [8333, 23646, 9333, 9340, 8888],
      "S3-compatible storage",
      "http://127.0.0.1:23646",
      null,
      "http://127.0.0.1:8333 · key stackyard · secret stackyard-secret",
    ),
    service("nats", "NATS", "2", [4222, 8222], "Message queue", "http://127.0.0.1:8222", null, "nats://127.0.0.1:4222"),
    service("ollama", "Ollama", "0", [11434], "Local AI models", null, "0.40.9", "http://127.0.0.1:11434 (OpenAI-style API at /v1)"),
  ];
  const serviceHandlers = new Set<(p: ServiceProgress) => void>();
  const packHandlers = new Set<(p: PackProgress) => void>();
  const shareHandlers = new Set<(p: ShareProgress) => void>();
  /** Plays a backup, export or restore's steps, as the app sends them. */
  async function packSteps(site: string, kind: "pack" | "restore" | "import" = "pack") {
    const send = (p: PackProgress) => packHandlers.forEach((h) => h(p));
    if (kind !== "import") {
      send({ site, stage: "database" });
      await new Promise((r) => setTimeout(r, 400));
      for (let done = 0; done <= 1840; done += 230) {
        send({ site, stage: "files", done, total: 1840 });
        await new Promise((r) => setTimeout(r, 100));
      }
    }
    if (kind === "pack") return;
    for (let done = 0; done <= 1840; done += 460) {
      send({ site, stage: "unpacking", done, total: 1840 });
      await new Promise((r) => setTimeout(r, 100));
    }
    send({ site, stage: "loading" });
    await new Promise((r) => setTimeout(r, 300));
  }
  const starterHandlers = new Set<(p: StarterProgress) => void>();
  // Like the app, a change to the sites tells every list of them.
  const sitesHandlers = new Set<() => void>();
  const sitesChanged = () => setTimeout(() => sitesHandlers.forEach((h) => h()), 0);
  const imageHandlers = new Set<(p: ImagesProgress) => void>();
  const videoHandlers = new Set<(p: VideosProgress) => void>();
  const ffmpegHandlers = new Set<(p: FfmpegProgress) => void>();
  const aiHandlers = new Set<(p: AiProgress) => void>();
  const aiTool = (
    id: string,
    name: string,
    maker: string,
    about: string,
    pkg: string,
    command: string,
    min_node: number,
    docs: string,
  ): AiTool => ({ id, name, maker, about, package: pkg, command, min_node, docs, installed: null, node: null, latest: null, update: false, installing: false });
  let aiTools: AiTool[] = [
    { ...aiTool("claude", "Claude Code", "Anthropic", "Anthropic's coding agent. Sign in with a Claude account or an API key.", "@anthropic-ai/claude-code", "claude", 22, "https://code.claude.com/docs/en/setup"), installed: "2.1.296", node: "24" },
    { ...aiTool("codex", "Codex CLI", "OpenAI", "OpenAI's coding agent. Sign in with ChatGPT or an API key.", "@openai/codex", "codex", 18, "https://github.com/openai/codex"), installed: "0.163.0", node: "24" },
    aiTool("gemini", "Gemini CLI", "Google", "Google's coding agent. Sign in with a Google account or an API key.", "@google/gemini-cli", "gemini", 20, "https://github.com/google-gemini/gemini-cli"),
    aiTool("copilot", "GitHub Copilot CLI", "GitHub", "GitHub's coding agent. Needs a Copilot plan.", "@github/copilot", "copilot", 22, "https://github.com/github/copilot-cli"),
    aiTool("qwen", "Qwen Code", "Qwen (Alibaba)", "Coding agent for Qwen models. Sign in with Qwen or use an API key.", "@qwen-code/qwen-code", "qwen", 22, "https://github.com/QwenLM/qwen-code"),
    aiTool("opencode", "OpenCode", "SST", "Open-source coding agent that works with many model providers.", "@opencode/cli", "opencode", 20, "https://github.com/sst/opencode"),
  ];
  const aiLatest: Record<string, string> = { claude: "2.1.302", codex: "0.163.0", gemini: "0.64.0", copilot: "1.0.98", qwen: "0.25.2", opencode: "2.0.32" };
  let ffmpeg: FfmpegStatus = { path: null, downloaded: false, version: null, installing: false };
  let videosStopped = false;
  const logs: Record<string, string[]> = {};
  const updateService = (id: string, change: (s: Service) => Service) => {
    services = services.map((s) => (s.id === id ? change(s) : s));
    return services;
  };
  const mod = (
    id: string,
    name: string,
    group: Module["group"],
    description: string,
    on: boolean,
    available: boolean,
  ): Module => ({ id, name, group, description, on_by_default: on, available, enabled: on && available });
  let pma: PhpMyAdminStatus = { installed: null, enabled: false, installing: false, url: null, local_url: null, problem: null };
  let modules: Module[] = [
    mod("php", "PHP", "runtime", "PHP versions for sites and the shell", true, true),
    mod("node", "Node.js", "runtime", "Node.js versions for sites and the shell", true, true),
    mod("python", "Python", "runtime", "Python versions for Django, Flask and FastAPI sites and the shell", false, true),
    mod("go", "Go", "runtime", "Go toolchains for Go sites and the shell", false, true),
    mod("java", "Java", "runtime", "Java JDKs (Eclipse Temurin) for Spring Boot, Quarkus and Micronaut sites and the shell", false, true),
    mod("bun", "Bun", "runtime", "Bun for Bun apps (Hono, Elysia) and the shell", false, true),
    mod("deno", "Deno", "runtime", "Deno for Deno apps (Fresh) and the shell", false, true),
    mod("dotnet", ".NET", "runtime", ".NET SDKs for ASP.NET Core sites and the shell", false, true),
    mod("caddy", "Caddy", "service", "Web server for local sites, with automatic HTTPS", true, true),
    mod("mysql", "MySQL", "service", "MySQL database server", true, true),
    mod("mariadb", "MariaDB", "service", "MySQL-compatible database (Windows and Linux)", false, true),
    mod("mailpit", "Mailpit", "service", "Catches outgoing mail for testing", false, true),
    mod("meilisearch", "Meilisearch", "service", "Fast search engine for apps, with a search preview page", false, true),
    mod("postgres", "PostgreSQL", "service", "PostgreSQL database server", false, true),
    mod("redis", "Redis", "service", "Cache and queues, for WordPress object cache and Laravel cache, sessions and queues", false, true),
    mod("mongodb", "MongoDB", "service", "Document database (MongoDB Community Server, downloaded from mongodb.com)", false, true),
    mod("seaweedfs", "SeaweedFS", "service", "S3-compatible storage for uploads and buckets, like MinIO or AWS S3", false, true),
    mod("nats", "NATS", "service", "Message queue with JetStream, for jobs and events between apps", false, true),
    mod("ollama", "Ollama", "service", "Run AI models on this computer, offline, for apps and AI tools (about 1.5 GB download)", false, true),
    mod("shell", "Stackyard Shell", "feature", "Terminal and PATH shims with each project's versions", true, true),
    mod("updates", "Updates", "feature", "Checks for new Stackyard versions every half hour and tells you; you choose when to install", true, true),
    mod("logs", "Log viewer", "feature", "Live logs from every service, with search", true, true),
    mod("ai", "AI coding tools", "feature", "Install Claude Code, Codex, Gemini CLI and more on Stackyard's Node.js, and open them in a site's folder", true, true),
    mod("mcp", "MCP server", "feature", "Lets AI coding tools see and manage sites and services", false, true),
    mod("databases", "Databases screen", "feature", "Browse tables, run queries, back up and restore MySQL, MariaDB and PostgreSQL", true, true),
    mod("remote", "Remote servers", "feature", "Upload and download site files over SFTP, FTPS or FTP (Cloudways, cPanel, any VPS)", true, true),
    mod("git", "Git", "feature", "Link sites to GitHub or any Git host, then pull, commit and push (uses Git on your computer)", true, true),
    mod("sitesettings", "Site settings", "feature", "Per-site folder served, domain ending, HTTPS, environment variables, PHP settings and a start command", true, true),
    mod("sitebackups", "Site backups", "feature", "Back up a site's files and database in one zip, and restore it", true, true),
    mod("sitetransfer", "Site import and export", "feature", "Pack a site, with its database and settings, into one file to open on another computer", true, true),
    mod("wordpress", "WordPress tools", "feature", "Plugins, themes, users, debug log, search and replace and WooCommerce tools for WordPress sites (WP-CLI is downloaded when you first use them)", true, true),
    mod("share", "Public links", "feature", "Share a local site at a temporary public address through Cloudflare's free quick tunnels (cloudflared is downloaded when you first use it)", false, true),
    mod("terminal", "Terminal", "feature", "A terminal in the window's panel that opens in a site's folder with its PHP and Node.js versions", true, true),
    mod("scheduler", "Task scheduler", "feature", "Run commands on a schedule in a project folder, like cron", false, true),
    mod("images", "Image optimizer", "feature", "Make WebP and AVIF copies of JPG and PNG images, and smaller JPGs and PNGs", true, true),
    mod("videos", "Video optimizer", "feature", "Make web-ready MP4, WebM and GIF copies of videos with FFmpeg (downloaded when you first use it)", true, true),
    mod("sleep", "Sleep when idle", "feature", "Stop MySQL, MariaDB and PHP after a while without use to free memory; the next visit starts them again", true, true),
    mod("workers", "Background workers", "feature", "Keep queue workers, schedulers and other commands running beside a site, with logs and restart on crash", true, true),
    mod("sitechecks", "Preview and checks", "feature", "A site's preview that reloads when you save, a broken-link and SEO check, and export as plain HTML", true, true),
    mod("customservices", "Your own services", "feature", "Run programs of your own as services, described in a file in services.d (start, stop, restart on crash, log)", true, true),
    mod("webhooks", "Webhook inspector", "feature", "Catch webhooks from payment providers and Git hosts, read them, pass them on to a site and send them again; runs only while switched on", true, true),
  ];
  let dbs: Database[] = [
    { name: "blog", tables: 3, size: 360448 },
    { name: "shop", tables: 3, size: 1769472 },
  ];
  let pgDbs: Database[] = [{ name: "analytics", tables: 2, size: 8_421_376 }];
  let backups: DbBackup[] = [
    { server: "mysql", database: "shop", file: "shop-20261014-020000.sql.gz", size: 412377, created: Date.now() - 22 * 3600_000 },
  ];
  // A rough stand-in for the core's schedule reading, enough for previews.
  const samplePreview = (schedule: string): SchedulePreview => {
    const s = schedule.trim().replace(/\s+/g, " ");
    const known: Record<string, [string, number]> = {
      "* * * * *": ["Every minute", 1],
      "*/5 * * * *": ["Every 5 minutes", 5],
      "*/15 * * * *": ["Every 15 minutes", 15],
      "0 * * * *": ["Every hour, on the hour", 60],
      "0 0 * * *": ["Every day at 00:00", 1440],
      "@daily": ["Every day at 00:00", 1440],
      "@hourly": ["Every hour, on the hour", 60],
      "30 2 * * *": ["Every day at 02:30", 1440],
    };
    if (s.split(" ").length !== 5 && !s.startsWith("@"))
      throw "a schedule has five parts: minute hour day month weekday, e.g. `*/5 * * * *`";
    const [description, every] = known[s] ?? [null, 60];
    const start = Math.ceil(Date.now() / 60_000) * 60_000;
    const first = every === 1 ? 0 : every;
    return { description, runs: [0, 1, 2].map((i) => start + (first + i * every) * 60_000) };
  };
  const task = (id: string, input: TaskInput, preview: SchedulePreview, last: TaskRun | null): Task => ({
    ...input,
    id,
    description: preview.description,
    next_run: input.enabled ? preview.runs[0] : null,
    last,
    running_since: null,
    problem: null,
  });
  let tasks: Task[] = [
    task(
      "k3v9xq2m",
      { name: "Laravel scheduler (blog)", command: "php artisan schedule:run", folder: "~/Code/blog", schedule: "* * * * *", enabled: true },
      samplePreview("* * * * *"),
      { started: Date.now() - 40_000, took_ms: 420, outcome: "succeeded", exit_code: 0, message: null, by_hand: false },
    ),
    task(
      "p7c2wd8n",
      { name: "Nightly backup", command: "./scripts/backup.sh", folder: "~/Code/shop", schedule: "30 2 * * *", enabled: true },
      samplePreview("30 2 * * *"),
      { started: Date.now() - 20 * 3600_000, took_ms: 8300, outcome: "failed", exit_code: 1, message: null, by_hand: false },
    ),
  ];
  let tld = ".stack";
  const previewFiles: Record<InterfaceFileName, InterfaceFile> = {
    settings: { path: "C:\\stackyard\\settings.toml", values: {}, error: null },
    keybindings: { path: "C:\\stackyard\\keybindings.toml", values: {}, error: null },
  };
  (window as unknown as { stackyardFiles: typeof previewFiles }).stackyardFiles = previewFiles;
  // Added themes, empty in the preview; push one from the console to try it.
  const previewThemes: ThemeFiles = { folder: "C:\\stackyard\\themes", themes: [], problems: [] };
  (window as unknown as { stackyardThemes: ThemeFiles }).stackyardThemes = previewThemes;
  const sample = (name: string, runtime: string, framework: string | null, parked: boolean, problem: string | null = null): Site => ({
    name,
    domain: `${name}.stack`,
    url: `https://${name}.stack`,
    local_url: `https://${name}.localhost`,
    path: `~/Code/${name}`,
    root: `~/Code/${name}${framework === "Laravel" ? "/public" : ""}`,
    runtime,
    framework,
    https: true,
    parked,
    address: true,
    problem,
    versions: [],
    project: { kind: "website", category: "site", folder: `~/Code/${name}` },
  });
  const isInstalled = (kind: RuntimeKind, version: string) =>
    runtimes.some((f) => f.kind === kind && f.versions.some((v) => v.version === version && v.installed));
  /** What the app reports for a site: its own runtime, then Node.js. */
  const withVersions = (site: Site): Site => {
    const [label, version] = site.runtime.split(" ");
    const labels: Record<string, RuntimeKind> = { PHP: "php", Node: "node", Python: "python", Go: "go", Java: "java", Bun: "bun", Deno: "deno", ".NET": "dotnet" };
    const main: RuntimeKind | null = labels[label] ?? null;
    const own = main && {
      kind: main,
      version,
      installed: isInstalled(main, version),
      from: site.parked ? ("default" as const) : ("site" as const),
      file: null,
      can_unset: site.parked,
    };
    const node = site.versions.find((v) => v.kind === "node" && v.from === "pinned");
    const versions: SiteVersion[] = own ? [own] : [];
    if (main !== "node")
      versions.push(
        node ?? { kind: "node", version: "22", installed: isInstalled("node", "22"), from: "default", file: null, can_unset: true },
      );
    return { ...site, versions };
  };
  let sites: Site[] = [
    sample("blog", "PHP 8.4", "Laravel", true),
    sample("shop", "Node 22 · dev server on port 5173", "Vite", true),
    sample("legacy", "PHP 7.4", "WordPress", false, "PHP 7.4 is not installed"),
  ];
  let siteLayout: SiteItem[] = [];
  let parked = ["~/Code"];
  let mockSitesFolder = "C:\\stackyard\\www";
  const moveListeners = new Set<(p: SiteMoveProgress) => void>();
  const autostart = new Set<string>();
  /** The sample WordPress site keeps its database in MySQL; the others have none. */
  const sizes: Record<string, SiteSize> = {};
  const mockSiteDb = (domain: string): SiteDb | null => {
    if (sites.find((s) => s.domain === domain)?.framework !== "WordPress") return null;
    const holder = services.find((s) => s.id === "mysql")!;
    const other = services.find((s) => s.id !== holder.id && s.ports.includes(3306) && s.state === "running");
    const running = holder.state === "running";
    return {
      database: "legacy",
      service: holder.id,
      service_name: holder.name,
      installed: holder.installed !== null,
      running,
      blocked_by: running ? null : (other?.name ?? null),
      blocked_by_id: running ? null : (other?.id ?? null),
      start_with_web: autostart.has(domain),
      found: true,
    };
  };
  const preview: DefenderExclusions = {
    paths: ["C:\\Users\\you\\AppData\\Roaming\\Stackyard", "D:\\Stackyard"],
    processes: ["php-cgi.exe", "mariadbd.exe", "mysqld.exe", "caddy.exe"],
  };
  let defender: DefenderStatus = {
    supported: true,
    wanted: preview,
    missing: preview,
    read_from_defender: false,
    command:
      "Add-MpPreference -ExclusionPath @('C:\\Users\\you\\AppData\\Roaming\\Stackyard','D:\\Stackyard')\nAdd-MpPreference -ExclusionProcess @('php-cgi.exe','mariadbd.exe','mysqld.exe','caddy.exe')",
  };
  let doctor: DoctorCheck[] = [
    { area: "web", level: "ok", title: "The web server is running", detail: "", fix: null },
    { area: "services", level: "ok", title: "No service stopped by a problem", detail: "", fix: null },
    { area: "setup", level: "ok", title: "Local names and HTTPS are set up", detail: "", fix: null },
    { area: "php", level: "fail", title: "PHP 8.2 is not installed", detail: "Used by legacy-api.stack", fix: { id: "install-php:8.2", label: "Install it" } },
    { area: "logs", level: "warn", title: "shop.stack's debug log is 367 MB", detail: "WordPress adds to it on every page, which slows the site down.", fix: { id: "clear-log:shop.stack", label: "Empty the log" } },
    { area: "disk", level: "ok", title: "41.2 GB free on the disk", detail: "", fix: null },
  ];
  const phpPreview: Record<string, PhpSettings> = {};
  let dumpsCatching = true;
  let previewDumps: Dump[] = [
    {
      time: Date.now() - 4000,
      host: "shop.stack",
      uri: "/checkout?step=2",
      method: "POST",
      file: "C:/Users/you/Stackyard/www/shop/app/Http/Controllers/CheckoutController.php",
      line: 42,
      text: 'array:3 [\n  "product" => "Blue mug"\n  "quantity" => 2\n  "coupon" => null\n]',
    },
    {
      time: Date.now() - 65000,
      host: "blog.stack",
      uri: "/hello-world/",
      method: "GET",
      file: "C:/Users/you/Stackyard/www/blog/wp-content/themes/blog/single.php",
      line: 12,
      text: 'WP_Post {#7\n  +ID: 1\n  +post_title: "Hello world!" (12)\n  +post_status: "publish"\n}',
    },
  ];
  let blueprints: Blueprint[] = [{ id: "shop-starter.zip", name: "Shop starter", runtime: "PHP 8.4", has_database: true, size: 61_400_000, created: Date.now() - 86_400_000 }];
  let startup: StartupSettings = { available: true, with_windows: false, start_services: false };
  const runningSites = new Set<string>(["shop.stack"]);
  const phones = new Set<string>();
  const phoneOf = (domain: string): PhoneLink => {
    if (!phones.has(domain)) return { on: false, url: null, qr: null };
    const cells = Array.from({ length: 25 * 25 }, (_, k) => ((k * 7919) % 11 < 5 ? `M${(k % 25) + 4} ${Math.floor(k / 25) + 4}h1v1h-1z` : "")).join("");
    return { on: true, url: "http://192.168.1.20:8800", qr: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 33 33"><rect width="33" height="33" fill="white"/><path d="${cells}" fill="black"/></svg>` };
  };
  const updateAllListeners = new Set<(p: import("./api").UpdateAllProgress) => void>();
  let aiModelList: import("./api").AiModel[] = [{ name: "qwen2.5-coder:7b", size: 4.68e9, modified_at: "2026-12-20T10:00:00Z" }];
  const aiModelListeners = new Set<(p: import("./api").AiModelProgress) => void>();
  let remote: import("./api").RemoteStatus = { allowed: true, on: false, connected: false, error: null, since: null };
  let remoteTokens: import("./api").RemoteToken[] = [
    { id: "t1", kind: "phone", name: "iPhone", created_at: "2026-12-20T18:00:00Z", last_used_at: "2026-12-21T21:10:00Z" },
    { id: "t2", kind: "ai", name: "Claude", created_at: "2026-12-21T09:00:00Z", last_used_at: null },
  ];
  let aiRulesText = "Use tabs for indentation.\nWrite a test for every bug fix.\n";
  const notesBySite: Record<string, { requests: PreviewRequest[]; agents: boolean }> = {};
  const notesOf = (domain: string): PreviewNotes => {
    const n = (notesBySite[domain] ??= {
      requests: [{ page: "/", text: "Make the logo a little bigger", done: false }],
      agents: false,
    });
    const open = n.requests.filter((r) => !r.done);
    return {
      requests: n.requests.map((r) => ({ ...r })),
      agents: n.agents,
      prompt: [
        `Please make these changes to the site https://${domain} (see AGENTS.md for the local setup):`,
        ...open.map((r) => `- On ${r.page}: ${r.text}`),
        "When one is done, tick it in .stackyard-requests.md.",
      ].join("\n"),
    };
  };
  let customServices: CustomService[] = [
    {
      id: "minio",
      file: "C:\\Users\\you\\AppData\\Roaming\\Stackyard\\services.d\\minio.toml",
      name: "MinIO",
      role: "Object storage",
      ports: [9000, 9001],
      web: "http://127.0.0.1:9001",
      error: null,
      state: { state: "stopped" },
    },
  ];
  const PREVIEW_WORKSPACE: WorkspaceContents = {
    format: 1,
    created: Date.now() - 3_600_000,
    made_by: "0.25.0",
    sites: [
      { name: "blog", domain: "blog.stack", file: "sites/blog.zip", has_database: true, size: 48_000_000 },
      { name: "shop", domain: "shop.stack", file: "sites/shop.zip", has_database: true, size: 310_000_000 },
      { name: "landing", domain: "landing.stack", file: "sites/landing.zip", has_database: false, size: 2_400_000 },
    ],
    has_settings: true,
    left_out: [],
  };
  let hooks: WebhookStatus = { on: false, url: null, public_url: null, forward: "", requests: [] };
const savedFiles = new Set<string>(["blog.stack"]);
  const appliedFiles = new Set<string>();
  const previewProjectFile = (domain: string): ProjectFileView => {
    const exists = savedFiles.has(domain);
    const pending = exists && !appliedFiles.has(domain);
    return {
      path: `C:\\Users\\you\\Code\\${domain.split(".")[0]}\\stackyard.toml`,
      exists,
      changes: pending ? ["PHP 8.3 → 8.4", "variable APP_ENV", "worker Queue"] : [],
      services: pending ? ["redis"] : [],
      problem: null,
      parked: false,
    };
  };
  const previewWorkers: Record<string, WorkerView[]> = {
    "shop.stack": [
      { name: "Queue", command: "php artisan queue:work --tries=3", auto_start: true, id: "worker-shop-queue", state: { state: "running", pid: 5120 } },
    ],
  };
  const workersOf = (domain: string): SiteWorkers => {
    const list = previewWorkers[domain] ?? [];
    const suggestions: Worker[] =
      domain === "shop.stack"
        ? [{ name: "Scheduler", command: "php artisan schedule:work", auto_start: false }].filter((x) => !list.some((w) => w.command === x.command))
        : [];
    return { workers: list, suggestions, parked: false };
  };
  const previewPhp = (version: string): PhpSettings =>
    (phpPreview[version] ??= {
      version,
      ini: `C:/Users/you/AppData/Roaming/Stackyard/config/php/${version}/php.ini`,
      limits: [
        ["memory_limit", "512M"], ["upload_max_filesize", "128M"], ["post_max_size", "128M"], ["max_execution_time", "300"],
        ["max_input_time", "300"], ["max_input_vars", "5000"], ["display_errors", "On"],
      ].map(([key, value]) => ({ key, value })),
      opcache: true,
      extensions: ["bz2", "curl", "exif", "fileinfo", "gd", "gmp", "intl", "ldap", "mbstring", "mysqli", "openssl", "pdo_mysql", "pdo_pgsql", "pdo_sqlite", "soap", "sodium", "sqlite3", "xsl", "zip"].map(
        (name) => ({ name, on: !["ldap", "soap", "xsl"].includes(name) }),
      ),
      xdebug: { installed: false, on: false, mode: "debug", port: 9003 },
    });
  let aiApps: AiApp[] = [
    { id: "claude-desktop", name: "Claude Desktop", file: "C:/Users/you/AppData/Roaming/Claude/claude_desktop_config.json", found: true, added: true, outdated: false },
    { id: "claude-code", name: "Claude Code", file: "C:/Users/you/.claude.json", found: true, added: false, outdated: false },
    { id: "codex", name: "ChatGPT desktop app and Codex", file: "C:/Users/you/.codex/config.toml", found: true, added: false, outdated: false },
    { id: "cursor", name: "Cursor", file: "C:/Users/you/.cursor/mcp.json", found: true, added: false, outdated: false },
    { id: "windsurf", name: "Windsurf", file: "C:/Users/you/.codeium/windsurf/mcp_config.json", found: false, added: false, outdated: false },
    { id: "vscode", name: "VS Code (Copilot)", file: "C:/Users/you/AppData/Roaming/Code/User/mcp.json", found: true, added: false, outdated: false },
    { id: "gemini", name: "Gemini CLI", file: "C:/Users/you/.gemini/settings.json", found: true, added: false, outdated: false },
    { id: "copilot-cli", name: "GitHub Copilot CLI", file: "C:/Users/you/.copilot/mcp-config.json", found: false, added: false, outdated: false },
    { id: "opencode", name: "opencode", file: "C:/Users/you/.config/opencode/opencode.json", found: false, added: false, outdated: false },
  ];
  let sleep: SleepSettings = { on: true, minutes: 20, keep_databases: false, keep_php: false };
  let system: SystemStatus = {
    needed: ["Send .stack names to Stackyard", "Trust Stackyard's local HTTPS certificate"],
    waiting_for_certificate: false,
    resolver: "mac-resolver",
    dns_running: true,
    ready_domains: [],
  };
  let terminal: TerminalStatus = {
    available: true,
    on: false,
    folder: "~/Library/Application Support/Stackyard/bin",
    places: [],
  };
  const tool = (name: string, title: string, description: string, action: boolean): McpTool => ({
    name,
    title,
    description,
    action,
    allowed: !action,
  });
  let mcp: McpStatus = {
    ask_first: true,
    setup: {
      program: "~/Library/Application Support/Stackyard/bin/stackyard",
      claude_code: 'claude mcp add --scope user stackyard -- "~/Library/Application Support/Stackyard/bin/stackyard" mcp',
      json: JSON.stringify(
        { mcpServers: { stackyard: { command: "~/Library/Application Support/Stackyard/bin/stackyard", args: ["mcp"] } } },
        null,
        2,
      ),
      codex: 'codex mcp add stackyard -- "~/Library/Application Support/Stackyard/bin/stackyard" mcp',
      chatgpt_web:
        "tunnel-client init --sample sample_mcp_stdio_local --profile stackyard --tunnel-id <your tunnel id> --mcp-command \"'~/Library/Application Support/Stackyard/bin/stackyard' mcp\"\ntunnel-client run --profile stackyard",
    },
    tools: [
      tool("find_app_actions", "Find what Stackyard can do", "Finds actions of the Stackyard app by words.", false),
      tool("get_app_info", "Read from Stackyard", "Runs a Stackyard app action that only reads.", false),
      tool("run_app_action", "Do anything in Stackyard", "Runs any Stackyard app action; risky ones wait for your approval.", true),
      tool("list_sites", "List sites", "Lists the local sites Stackyard serves.", false),
      tool("list_services", "List services", "Lists the services and whether they run.", false),
      tool("list_runtimes", "List runtimes", "Lists installed PHP, Node.js, Python, Go and Java versions.", false),
      tool("list_databases", "List databases", "Lists MySQL, MariaDB or PostgreSQL databases and their tables.", false),
      tool("read_logs", "Read a log", "Returns the last lines of a service's log.", false),
      tool("list_tasks", "List scheduled tasks", "Lists scheduled tasks and how their last run went.", false),
      tool("list_backups", "List backups", "Lists database and site backups.", false),
      tool("upload_ignore_list", "List files kept off servers", "Lists files and folders never uploaded to a server.", false),
      tool("start_service", "Start a service", "Starts an installed service in the background.", true),
      tool("stop_service", "Stop a service", "Stops a running service.", true),
      tool("restart_service", "Restart a service", "Stops a service and starts it again.", true),
      tool("create_site", "Create a site", "Adds a local site for a project folder.", true),
      tool("set_site_runtime", "Switch a site's version", "Switches the PHP, Node.js, Python, Go or Java version a site runs on.", true),
      tool("install_runtime", "Install a runtime version", "Downloads and installs a PHP, Node.js, Python, Go or Java version.", true),
      tool("backup_database", "Back up a database", "Saves a database to a new file in the backups folder.", true),
      tool("backup_site", "Back up a site", "Packs a site's files and database into a new zip.", true),
      tool("query_database", "Query a database", "Runs one read-only SELECT on MySQL or MariaDB.", true),
      tool("change_database", "Change a database", "Runs SQL that changes data or tables; never drops a database.", true),
      tool("list_wordpress_environments", "List WordPress environments", "Lists WordPress sites, their stagings and live sites.", false),
      tool("wordpress_overview", "Look at a WordPress site", "Versions, plugins, themes, debug settings and snapshots of a WordPress site.", false),
      tool("read_wordpress_log", "Read a WordPress debug log", "Returns the last lines of a WordPress site's debug.log.", false),
      tool("create_wordpress_staging", "Create a WordPress staging", "Makes a full copy of a WordPress site to try changes on.", true),
      tool("set_wordpress_debug", "Switch WordPress debugging", "Switches WP_DEBUG and the other debug settings in a local copy.", true),
      tool("run_wp_cli", "Run WP-CLI", "Runs a WP-CLI command in a local WordPress site.", true),
      tool("merge_wordpress_staging", "Merge a WordPress staging", "Lists or merges a staging's changes into another copy.", true),
      tool("destroy_wordpress_staging", "Destroy a WordPress staging", "Moves a staging to the trash for 7 days.", true),
    ],
    activity: [
      { at: Date.now() - 60_000, client: "claude-code", tool: "list_sites", summary: "", ok: true },
      {
        at: Date.now() - 30_000,
        client: "claude-code",
        tool: "start_service",
        summary: "caddy",
        ok: false,
        error: "Start a service is turned off.",
      },
    ],
  };
  const logTicks: Record<string, number> = {};
  const warn = (t: string) =>
    t === ".local" ? ".local is used by Bonjour/mDNS for devices on your network" : null;
  // What the preview's terminal prints for a command, worded like the real one.
  let nextPid = 4205;
  const consoleReply = (command: string): string[] => {
    const installed = (kind: RuntimeKind) =>
      runtimes.find((f) => f.kind === kind)?.versions.find((v) => v.default && v.installed)?.installed;
    if (command === "stackyard status") {
      const shown = services.filter((s) => s.installed);
      const width = Math.max(...shown.map((s) => s.name.length));
      const web = shown.some((s) => s.id === "caddy" && s.state === "running");
      return [
        "Stackyard is running in the Stackyard app (pid 4180).",
        ...shown.map((s) => `  ${s.name.padEnd(width)} ${s.state === "running" ? `running (pid ${s.pid})` : s.state}`),
        ...(web ? sites.map((s) => `  ${s.https ? "https" : "http"}://${s.domain}`) : []),
      ];
    }
    if (/^(claude|codex|gemini)\b/.test(command)) {
      const tool = command.split(" ")[0];
      return [
        "",
        `  ${tool === "claude" ? "Claude Code" : tool === "codex" ? "OpenAI Codex" : "Gemini CLI"} (browser preview)`,
        "",
        "  Reading resources/views/home.blade.php",
        "  Editing resources/css/app.css (+42 -8)",
        "  Running npm run build",
        "",
        "  Done. The new hero section is on redesign.shop.stack. Anything else?",
        "",
        "> ",
      ];
    }
    if (command === "php -v" && installed("php")) return [`PHP ${installed("php")} (cli) (NTS)`];
    if (command === "node -v" && installed("node")) return [`v${installed("node")}`];
    return [command, "(the browser preview has no real shell)"];
  };
  const mockWpVersions = new Map<string, string>();
  const mock: Api = {
    listRuntimes: async () => runtimes,
    installRuntime: async (kind, version) => {
      updateVersion(kind, version, (v) => ({ ...v, installing: true }));
      const total = 30_000_000;
      for (let done = 0; done <= total; done += 3_000_000) {
        progressHandlers.forEach((h) => h({ kind, version, step: "downloading", done, total }));
        await new Promise((r) => setTimeout(r, 120));
      }
      progressHandlers.forEach((h) => h({ kind, version, step: "unpacking" }));
      await new Promise((r) => setTimeout(r, 300));
      updateVersion(kind, version, (v) => ({ ...v, installing: false, installed: `${version}.0` }));
      fixDefault(kind);
      return runtimes;
    },
    uninstallRuntime: async (kind, version) => {
      updateVersion(kind, version, (v) => ({ ...v, installed: null, default: false }));
      fixDefault(kind);
      return runtimes;
    },
    setDefaultRuntime: async (kind, version) => {
      runtimes = runtimes.map((f) =>
        f.kind !== kind ? f : { ...f, versions: f.versions.map((v) => ({ ...v, default: v.version === version })) },
      );
      return runtimes;
    },
    onInstallProgress: async (handler) => {
      progressHandlers.add(handler);
      return () => progressHandlers.delete(handler);
    },
    listServices: async () => services,
    installService: async (id) => {
      updateService(id, (s) => ({ ...s, installing: true }));
      for (let done = 0; done <= 40_000_000; done += 5_000_000) {
        serviceHandlers.forEach((h) => h({ id, step: "downloading", done, total: 40_000_000 }));
        await new Promise((r) => setTimeout(r, 100));
      }
      return updateService(id, (s) => ({ ...s, installing: false, installed: `${s.version}.0` }));
    },
    uninstallService: async (id) => updateService(id, (s) => ({ ...s, installed: null, state: "stopped" })),
    startService: async (id) => {
      const busy = services.find((s) => s.id !== id && s.state === "running" && s.ports.some((p) => services.find((x) => x.id === id)!.ports.includes(p)));
      if (busy) throw `port ${busy.ports[0]} is already in use, so ${services.find((s) => s.id === id)!.name} cannot start`;
      logs[id] = [...(logs[id] ?? []), `started ${id} (sample log line)`];
      return updateService(id, (s) => ({ ...s, state: "running", pid: (nextPid += 37) }) as Service);
    },
    startAllServices: async () => {
      const problems: string[] = [];
      for (const s of services.filter((x) => x.installed && x.state !== "running")) {
        try {
          await mock.startService(s.id);
        } catch {
          // Like the app: a service that shares ports with a running one is skipped.
        }
      }
      return { services, problems };
    },
    stopService: async (id) => {
      logs[id] = [...(logs[id] ?? []), `stopped ${id}`];
      return updateService(id, (s) => ({ ...s, state: "stopped" }) as Service);
    },
    serviceLog: async (id) => logs[id] ?? [],
    openLocalPage: async (url) => void window.open(url, "_blank", "noopener"),
    onServiceProgress: async (handler) => {
      serviceHandlers.add(handler);
      return () => serviceHandlers.delete(handler);
    },
    getTld: async () => ({ tld, warning: warn(tld) }),
    setTld: async (value) => {
      const clean = value.trim().replace(/^\.+/, "").toLowerCase();
      if (!/^[a-z0-9-]+(\.[a-z0-9-]+)*$/.test(clean)) throw `invalid domain ending "${value}"`;
      tld = `.${clean}`;
      return { tld, warning: warn(tld) };
    },
    languageFiles: async () => ({ folder: "C:\\stackyard\\languages", languages: [], problems: [] }),
    openLanguagesFolder: async () => {},
    // The preview keeps both files in memory; edit them from the console with
    // window.stackyardFiles to see live reload and the Problems panel.
    interfaceSettings: async () => ({ ...previewFiles.settings }),
    saveInterfaceSettings: async (values) => void (previewFiles.settings = { ...previewFiles.settings, values, error: null }),
    keybindings: async () => ({ ...previewFiles.keybindings }),
    saveKeybindings: async (values) => void (previewFiles.keybindings = { ...previewFiles.keybindings, values, error: null }),
    showInterfaceFile: async () => {},
    themeFiles: async () => ({ ...previewThemes, themes: [...previewThemes.themes] }),
    importTheme: async () => {
      throw "Importing a theme needs the Stackyard app.";
    },
    removeTheme: async (id) => void (previewThemes.themes = previewThemes.themes.filter((t) => t.id !== id)),
    openThemesFolder: async () => {},
    pickThemeFile: async () => "C:\\Users\\you\\Downloads\\theme.json",
    listModules: async () => modules,
    setModule: async (id, enabled) => {
      modules = modules.map((m) => (m.id === id && m.available ? { ...m, enabled } : m));
      return modules;
    },
    listSites: async () => {
      const at = new Map(flatten(arrange(siteLayout, sites.map((s) => s.domain))).map((d, i) => [d, i]));
      sites = sites.map(withVersions).sort((a, b) => (at.get(a.domain) ?? 0) - (at.get(b.domain) ?? 0));
      return sites;
    },
    siteLayout: async () => arrange(siteLayout, sites.map((s) => s.domain)),
    setSiteLayout: async (items) => {
      siteLayout = items;
      sitesChanged();
      return arrange(siteLayout, sites.map((s) => s.domain));
    },
    phpUpgradeCheck: async (_domain, version) => {
      await new Promise((r) => setTimeout(r, 1200));
      return {
        php: `${version}.1`,
        files: 3812,
        more: false,
        issues: [
          { part: "Plugin: old-slider", file: "includes/admin.php", line: 212, level: "breaks", what: "create_function", detail: "removed in PHP 8.0" },
          { part: "Plugin: old-slider", file: "slider.php", line: 48, level: "breaks", what: "syntax", detail: "syntax error, unexpected token \"{\"" },
          { part: "Theme: neat", file: "functions.php", line: 77, level: "warns", what: "utf8_encode", detail: "deprecated since PHP 8.2" },
        ],
        clean: ["Plugin: woocommerce", "Plugin: akismet", "Theme: twentytwentyfive"],
      };
    },
    setSiteVersion: async (domain, kind, version) => {
      sites = sites.map((site) => {
        if (site.domain !== domain) return site;
        const own = site.runtime.toLowerCase().startsWith(kind);
        if (own && version) {
          const rest = site.runtime.split(" ").slice(2).join(" ");
          const name = { php: "PHP", node: "Node", python: "Python", go: "Go", java: "Java", bun: "Bun", deno: "Deno", dotnet: ".NET" }[kind];
          return withVersions({ ...site, runtime: [name, version, rest].filter(Boolean).join(" "), problem: null });
        }
        const pinned: SiteVersion[] = version
          ? [{ kind, version, installed: isInstalled(kind, version), from: "pinned", file: ".stackyard", can_unset: true }]
          : [];
        return withVersions({ ...site, versions: pinned });
      });
      return sites;
    },
    addSite: async ({ name, path, runtime, https, kind, category, address = true }) => {
      if (!/^[a-z0-9]([a-z0-9-]*[a-z0-9])?$/.test(name)) throw `invalid site name "${name}"`;
      const domain = name + tld;
      if (sites.some((s) => s.domain === domain)) throw `a site named "${domain}" already exists`;
      const scheme = https ? "https" : "http";
      const site: Site = {
        ...sample(name, runtime === "Auto" ? "Static" : runtime, null, false),
        domain,
        url: address ? `${scheme}://${domain}` : `http://${name}.localhost`,
        local_url: address ? `${scheme}://${name}.localhost` : `http://${name}.localhost`,
        path: path || `C:\\stackyard\\www\\${name}`,
        root: path || `C:\\stackyard\\www\\${name}`,
        https: https && address,
        address,
        project: { kind: kind ?? "website", category: category ?? (kind && kind !== "website" ? "app" : "site"), folder: path },
      };
      sites = [site, ...sites];
      sitesChanged();
      return sites;
    },
    addProject: async ({ name, kind, path, https }) => {
      const folder = path || `C:\\stackyard\\www\\${name}`;
      const all = await mock.addSite({ name, path: folder, runtime: "Static", https, kind });
      sites = all.map((s) => (s.name === name ? { ...s, project: { kind, category: "app", folder } } : s));
      sitesChanged();
      return sites;
    },
    setProjectKind: async (domain, kind) => {
      await new Promise((r) => setTimeout(r, 600));
      sites = sites.map((s) => (s.domain === domain ? { ...s, project: { ...s.project, kind } } : s));
      sitesChanged();
      return sites;
    },
    setSiteCategory: async (domain, category) => {
      sites = sites.map((s) => (s.domain === domain ? { ...s, parked: false, project: { ...s.project, category } } : s));
      sitesChanged();
      return sites;
    },
    listStarters: async () => PREVIEW_STARTERS,
    addStarterSite: async ({ name, starter, path, https, category, address }) => {
      const what = PREVIEW_STARTERS.find((s) => s.id === starter)?.name ?? starter;
      const steps = [`Finding the latest ${what}…`, ...[10, 35, 60, 85, 100].map((p) => `Downloading ${what}… ${p}%`), `Unpacking ${what}…`, "Making the database…"];
      for (const message of steps) {
        starterHandlers.forEach((h) => h({ name, message }));
        await new Promise((r) => setTimeout(r, 500));
      }
      const runtime = ["wordpress", "woocommerce", "wordpress-sqlite", "laravel", "symfony", "drupal", "joomla"].includes(starter) ? "PHP 8.4" : starter === "django" ? "Python 3.14" : ["static", "python-scripts"].includes(starter) ? "Static" : "Node 22";
      const chosen = PREVIEW_STARTERS.find((s) => s.id === starter);
      const all = await mock.addSite({ name, path: path || `C:\\stackyard\\www\\${name}`, runtime, https, category: category ?? chosen?.category, address });
      const label = starter === "woocommerce" ? "WordPress" : (chosen?.name ?? null);
      sites = all.map((s) => (s.name === name ? { ...s, framework: label } : s));
      sitesChanged();
      return sites;
    },
    pickImages: async () => {
      const typed = window.prompt("Image paths, separated by commas", "C:\\stackyard\\www\\blog\\hero.jpg");
      return typed ? typed.split(",").map((p) => p.trim()).filter(Boolean) : [];
    },
    findImages: async (paths) => ({ count: paths.length * 6, size: paths.length * 9_400_000 }),
    optimizeImages: async (paths, options) => {
      const files = paths.flatMap((p) =>
        /\.(jpe?g|png)$/i.test(p) ? [p] : ["hero.jpg", "team.png", "logo.png"].map((f) => `${p}\\img\\${f}`),
      );
      const results: ImageResult[] = [];
      for (const [i, source] of files.entries()) {
        await new Promise((r) => setTimeout(r, 350));
        const size = 1_200_000 + i * 300_000;
        const ratio: Record<ImageFormat, number> = { webp: 0.18, avif: 0.11, same: 0.62 };
        const result: ImageResult = {
          source,
          size,
          error: null,
          made: options.formats.map((format) => ({
            format,
            path: source.replace(/\.[a-z]+$/i, format === "same" ? ".min$&" : `.${format}`),
            size: Math.round(size * ratio[format] * (options.quality / 80)),
            skipped: null,
          })),
        };
        results.push(result);
        imageHandlers.forEach((h) => h({ done: i + 1, total: files.length, result }));
      }
      return results;
    },
    onImagesProgress: async (handler) => {
      imageHandlers.add(handler);
      return () => imageHandlers.delete(handler);
    },
    pickVideos: async () => {
      const typed = window.prompt("Video paths, separated by commas", "C:\\stackyard\\www\\blog\\intro.mp4");
      return typed ? typed.split(",").map((p) => p.trim()).filter(Boolean) : [];
    },
    aiTools: async () => aiTools,
    notify: async (title, body) => console.info("notice:", title, body),
    aiSpend: async (days) => {
      const per_day = Array.from({ length: days }, (_, i) => {
        const day = new Date(Date.now() - (days - 1 - i) * 86_400_000).toISOString().slice(0, 10);
        const cost = i % 6 === 5 ? 0 : 0.4 + ((i * 37) % 23) / 4;
        return { day, cost, tokens: Math.round(cost * 900_000) };
      });
      const tokens = (m: number) => ({ input: 40_000 * m, output: 90_000 * m, cache_write: 400_000 * m, cache_read: 9_000_000 * m });
      const rows = [
        { site: "shop.stack", folder: "C:\\Sites\\shop", tool: "claude-code" as const, model: "claude-opus-5-6", tokens: tokens(3), cost: 18.42, sessions: 14 },
        { site: "blog.stack", folder: "D:\\Sites\\blog", tool: "codex" as const, model: "gpt-6.2-sol", tokens: tokens(1), cost: 4.1, sessions: 5 },
        { site: "shop.stack", folder: "C:\\Sites\\shop", tool: "claude-code" as const, model: "claude-haiku-5-5", tokens: tokens(0.5), cost: 0.21, sessions: 9 },
        { site: null, folder: "C:\\Users\\me\\scratch", tool: "claude-code" as const, model: "claude-sonnet-5-6", tokens: tokens(0.8), cost: 2.66, sessions: 3 },
      ];
      return {
        days,
        rows,
        per_day,
        cost: per_day.reduce((a, d) => a + d.cost, 0),
        tokens: tokens(5.3),
        sessions: 31,
        unpriced: [],
        prices_checked: "2026-12-21",
        sources: ["C:\\Users\\me\\.claude\\projects", "C:\\Users\\me\\.codex\\sessions"],
      };
    },
    checkAiTools: async () => {
      await new Promise((r) => setTimeout(r, 300));
      return (aiTools = aiTools.map((t) => {
        const latest = aiLatest[t.id] ?? null;
        return { ...t, latest, update: !!t.installed && !!latest && t.installed !== latest };
      }));
    },
    installAiTool: async (id) => {
      const tool = aiTools.find((t) => t.id === id);
      if (!tool) throw new Error(`no AI tool "${id}"`);
      aiHandlers.forEach((h) => h({ id, text: `Installing ${tool.name} with npm…` }));
      await new Promise((r) => setTimeout(r, 1500));
      const latest = aiLatest[id] ?? "1.0.0";
      return (aiTools = aiTools.map((t) => (t.id === id ? { ...t, installed: latest, latest, update: false, node: "24" } : t)));
    },
    removeAiTool: async (id) => (aiTools = aiTools.map((t) => (t.id === id ? { ...t, installed: null, node: null, update: false } : t))),
    openAiTool: async () => {},
    openAiToolDocs: async (id) => {
      const docs = aiTools.find((t) => t.id === id)?.docs;
      if (docs) window.open(docs, "_blank");
    },
    onAiProgress: async (handler) => {
      aiHandlers.add(handler);
      return () => aiHandlers.delete(handler);
    },
    ffmpegStatus: async () => ffmpeg,
    installFfmpeg: async () => {
      for (const done of [0, 40, 90, 156]) {
        ffmpegHandlers.forEach((h) => h({ step: "downloading", done: done * 1_000_000, total: 156_000_000 }));
        await new Promise((r) => setTimeout(r, 300));
      }
      ffmpegHandlers.forEach((h) => h({ step: "unpacking" }));
      ffmpeg = { path: "C:\\stackyard\\tools\\ffmpeg\\bin\\ffmpeg.exe", downloaded: true, version: "ffmpeg version n9.0", installing: false };
      return ffmpeg;
    },
    removeFfmpeg: async () => (ffmpeg = { path: null, downloaded: false, version: null, installing: false }),
    onFfmpegProgress: async (handler) => {
      ffmpegHandlers.add(handler);
      return () => ffmpegHandlers.delete(handler);
    },
    findVideos: async (paths) => ({ count: paths.length * 2, size: paths.length * 48_000_000 }),
    optimizeVideos: async (paths, options) => {
      videosStopped = false;
      const files = paths.flatMap((p) => (/\.[a-z0-9]+$/i.test(p) ? [p] : [`${p}\\media\\intro.mp4`, `${p}\\media\\demo.mov`]));
      const results: VideoResult[] = [];
      const ratio: Record<VideoFormat, number> = { mp4: 0.32, webm: 0.24, gif: 1.6 };
      for (const [i, source] of files.entries()) {
        for (const format of options.formats) {
          for (const percent of [0, 35, 70, 100]) {
            if (videosStopped) return results;
            videoHandlers.forEach((h) => h({ done: i, total: files.length, current: source, format, percent, result: null }));
            await new Promise((r) => setTimeout(r, 200));
          }
        }
        const size = 24_000_000 + i * 6_000_000;
        const result: VideoResult = {
          source,
          size,
          error: null,
          made: options.formats.map((format) => ({
            format,
            path: source.replace(/\.[a-z0-9]+$/i, `.${format}`),
            size: Math.round(size * ratio[format]),
            skipped: null,
          })),
        };
        results.push(result);
        videoHandlers.forEach((h) => h({ done: i + 1, total: files.length, current: null, format: null, percent: null, result }));
      }
      return results;
    },
    stopVideos: async () => {
      videosStopped = true;
    },
    onVideosProgress: async (handler) => {
      videoHandlers.add(handler);
      return () => videoHandlers.delete(handler);
    },
    onDrop: async () => () => {},
    onDragHover: async () => () => {},
    onStarterProgress: async (handler) => {
      starterHandlers.add(handler);
      return () => starterHandlers.delete(handler);
    },
    removeSite: async (name) => {
      sites = sites.filter((s) => s.domain !== name && s.name !== name);
      sitesChanged();
      return sites;
    },
    siteRemoveExtras: async (name) => ({
      database: { server: "mysql", name: name.replace(/\.\w+$/, "").replace(/\W/g, "_") },
      database_shared: false,
      files: [`C:\\stackyard\\backups\\sites\\${name}`, `C:\\stackyard\\config\\sites\\${name}`],
    }),
    listParked: async () => parked,
    sitesFolder: async () => mockSitesFolder,
    setSitesFolder: async (path) => (mockSitesFolder = path),
    pickFolder: async (_title, start) => window.prompt("Folder", start ?? "") || null,
    setupStatus: async () => ({
      needed: new URLSearchParams(location.search).has("setup"),
      home: "C:\\stackyard",
      default_home: "C:\\stackyard",
      default_sites_folder: "C:\\stackyard\\www",
      existing: null,
      choices: null,
      move_error: null,
      offers: [
        { id: "php", name: "PHP", group: "runtime", description: "PHP versions for sites and the shell", version: "8.5", recommended: true },
        { id: "node", name: "Node.js", group: "runtime", description: "Node.js versions for sites and the shell", version: "24", recommended: true },
        { id: "python", name: "Python", group: "runtime", description: "Python versions for Django, Flask and FastAPI sites and the shell", version: "3.15", recommended: false },
        { id: "go", name: "Go", group: "runtime", description: "Go toolchains for Go sites and the shell", version: "1.27", recommended: false },
        { id: "java", name: "Java", group: "runtime", description: "Java JDKs (Eclipse Temurin) for Spring Boot, Quarkus and Micronaut sites and the shell", version: "25", recommended: false },
        { id: "caddy", name: "Caddy", group: "service", description: "Web server for local sites, with automatic HTTPS", version: null, recommended: true },
        { id: "mysql", name: "MySQL", group: "service", description: "MySQL database server", version: null, recommended: true },
        { id: "mariadb", name: "MariaDB", group: "service", description: "MySQL-compatible database (Windows and Linux)", version: null, recommended: false },
        { id: "phpmyadmin", name: "phpMyAdmin", group: "service", description: "Full database manager in your browser at phpmyadmin.stack: import, export, edit tables", version: null, recommended: true },
        { id: "mailpit", name: "Mailpit", group: "service", description: "Catches outgoing mail for testing", version: null, recommended: true },
        { id: "postgres", name: "PostgreSQL", group: "service", description: "PostgreSQL database server", version: null, recommended: false },
        { id: "meilisearch", name: "Meilisearch", group: "service", description: "Fast search engine for apps", version: null, recommended: false },
        { id: "mongodb", name: "MongoDB", group: "service", description: "Document database", version: null, recommended: false },
        { id: "seaweedfs", name: "SeaweedFS", group: "service", description: "S3-compatible storage", version: null, recommended: false },
        { id: "nats", name: "NATS", group: "service", description: "Message queue", version: null, recommended: false },
      ],
    }),
    phpMyAdminStatus: async () => pma,
    installPhpMyAdmin: async () => {
      await new Promise((r) => setTimeout(r, 800));
      pma = { ...pma, installed: "5.2.2", enabled: true, url: "https://phpmyadmin.stack", local_url: "https://phpmyadmin.localhost" };
      return pma;
    },
    uninstallPhpMyAdmin: async () => {
      pma = { ...pma, installed: null, enabled: false, url: null, local_url: null };
      return pma;
    },
    openPhpMyAdmin: async () => {},
    setupChoose: async () => false,
    setupApply: async () => {},
    dataFolder: async () => ({ path: "C:\\stackyard", can_move: true, move_error: null }),
    moveDataFolder: async () => {
      throw "The browser preview can't move files.";
    },
    setupFinish: async () => {},
    parkFolder: async (path) => {
      if (!path.trim()) throw "choose a folder";
      parked = parked.includes(path) ? parked : [...parked, path];
      return parked;
    },
    unparkFolder: async (path) => {
      parked = parked.filter((p) => p !== path);
      sites = sites.filter((s) => !s.parked || parked.length > 0);
      return parked;
    },
    systemStatus: async () => system,
    runSystemSetup: async () => {
      await new Promise((r) => setTimeout(r, 400));
      system = { ...system, needed: [], ready_domains: sites.map((s) => s.domain) };
      return system;
    },
    defenderStatus: async () => defender,
    sleepSettings: async () => sleep,
    siteWorkers: async (domain) => workersOf(domain),
    projectFile: async (domain) => previewProjectFile(domain),
    htaccessReport: async () => ({
      caddy: [],
      files: [".htaccess", "storage/.htaccess"],
      done: [".htaccess: sending other paths to index.php needs nothing (Caddy's PHP handling does it)", ".htaccess: /old-shop redirects to /shop (301)", "storage/.htaccess: /storage is private (403)"],
      left: [".htaccess:14: php_value upload_max_filesize 64M"],
    }),
    copiesList: async (parent) => copies.filter((c) => parent === null || c.parent === parent),
    copyOf: async (domain) => copies.find((c) => c.domain === domain) ?? null,
    copyCreate: async (n) => {
      const parent = sites.find((s) => s.domain === n.parent);
      const made: CopyInfo = { name: n.name, domain: `${n.name}.${n.parent}`, parent: n.parent, folder: `${parent?.path ?? ""}@${n.name}`, created: Date.now(), database: n.database ? { server: "mysql", name: `${n.parent.split(".")[0]}_${n.name}` } : undefined, parent_database: n.database ? { server: "mysql", name: n.parent.split(".")[0] } : undefined };
      copies.push(made);
      return made;
    },
    copyChanges: async (domain) => ({
      copy: copies.find((c) => c.domain === domain)!,
      files: [
        { path: "resources/views/home.blade.php", what: "changed", conflict: false, size: 4_210 },
        { path: "resources/css/app.css", what: "changed", conflict: true, size: 18_400 },
        { path: "public/images/hero.webp", what: "added", conflict: false, size: 182_000 },
        { path: "resources/views/old-banner.blade.php", what: "deleted", conflict: false, size: 0 },
      ],
      site_only: 1,
    }),
    copyMerge: async (_domain, take) => ({ files: 3 + take.length, skipped: 1 - take.length, undo: String(Date.now()) }),
    copyUndo: async () => 3,
    copyMergeDatabase: async () => "2026-11-30-2300.sql.gz",
    copyRemove: async (domain) => {
      copies = copies.filter((c) => c.domain !== domain);
    },
    onCopyProgress: async () => () => {},
    phoneLink: async (domain) => phoneOf(domain),
    setPhoneLink: async (domain, on) => {
      if (on) phones.add(domain);
      else phones.delete(domain);
      return phoneOf(domain);
    },
    siteCache: async (domain) => cacheOf(domain),
    setSiteCache: async (domain, on) => {
      if (on) cached.add(domain);
      else cached.delete(domain);
      return cacheOf(domain);
    },
    serviceUsage: async () =>
      services
        .filter((s) => s.state === "running")
        .map((s, i) => ({ id: s.id, memory: [212, 48, 96][i % 3] * 1024 * 1024, cpu_ms: Math.round(performance.now() / (8 + i)), processes: s.id === "caddy" ? 1 : 2, uptime_s: 3600 + i * 900 })),
    startupSettings: async () => startup,
    setStartupSettings: async (with_windows, start_services) => (startup = { ...startup, with_windows, start_services }),
    siteRunning: async (domain) => runningSites.has(domain),
    setSiteRunning: async (domain, on) => {
      if (on) runningSites.add(domain);
      else runningSites.delete(domain);
      return on;
    },
    duplicateSite: async (domain, name) => {
      if (!/^[a-z0-9-]+$/i.test(name)) throw "use letters, digits and - for the name";
      const from = sites.find((x) => x.domain === domain);
      const tld = from ? from.domain.slice(from.name.length) : ".stack";
      if (sites.some((x) => x.domain === name + tld)) throw `${name}${tld} already exists`;
      if (from) sites = [...sites, { ...from, name, domain: name + tld, url: `https://${name}${tld}`, path: from.path.replace(/[^\\/]+$/, name) }];
      return { sites, domain: name + tld, notes: [] };
    },
    listBlueprints: async () => blueprints,
    saveBlueprint: async (domain, title) => {
      const b: Blueprint = { id: `${title.toLowerCase().replace(/[^a-z0-9]+/g, "-")}.zip`, name: title, runtime: sites.find((x) => x.domain === domain)?.runtime ?? "PHP 8.4", has_database: true, size: 48_200_000, created: Date.now() };
      blueprints = [b, ...blueprints.filter((x) => x.id !== b.id)];
      return b;
    },
    removeBlueprint: async (id) => (blueprints = blueprints.filter((b) => b.id !== id)),
    siteFromBlueprint: async (_id, name) => ({ sites, domain: `${name}.stack`, notes: [] }),
    changeSiteAddress: async (domain, name) => {
      const from = sites.find((x) => x.domain === domain);
      if (!from) throw `no site named ${domain}`;
      const next = name + from.domain.slice(from.name.length);
      if (sites.some((x) => x.domain === next)) throw `${next} already exists`;
      sites = sites.map((x) => (x.domain === domain ? { ...x, name, domain: next, url: `https://${next}` } : x));
      return { sites, domain: next, notes: [] };
    },
    resetWordpress: async (domain) => `${domain}-2026-11-30-0210.zip`,
    applyProjectFile: async (domain) => {
      const done = [...previewProjectFile(domain).changes, ...previewProjectFile(domain).services.map((s) => `started ${s}`)];
      appliedFiles.add(domain);
      return done;
    },
    saveProjectFile: async (domain) => {
      savedFiles.add(domain);
      appliedFiles.add(domain);
      return previewProjectFile(domain);
    },
    saveSiteWorkers: async (domain, list) => {
      const names = new Set<string>();
      for (const w of list) {
        if (!w.name.trim() || !w.command.trim()) throw "each worker needs a name and a command";
        const slug = w.name.trim().toLowerCase();
        if (names.has(slug)) throw `two workers are called "${w.name.trim()}"; give each its own name`;
        names.add(slug);
      }
      const old = previewWorkers[domain] ?? [];
      previewWorkers[domain] = list.map((w) => ({
        ...w,
        name: w.name.trim(),
        command: w.command.trim(),
        id: `worker-${domain}-${w.name.trim().toLowerCase()}`,
        state: old.find((o) => o.name === w.name.trim())?.state ?? { state: "stopped" },
      }));
      return workersOf(domain);
    },
    workerAction: async (domain, name, action) => {
      previewWorkers[domain] = (previewWorkers[domain] ?? []).map((w) =>
        w.name === name ? { ...w, state: action === "stop" ? { state: "stopped" } : { state: "running", pid: (nextPid += 37) } } : w,
      );
      return workersOf(domain);
    },
    previewWatch: async () => {},
    onSiteFilesChanged: async () => () => {},
    siteCheck: async (domain) => {
      await new Promise((r) => setTimeout(r, 900));
      return {
        start: `https://${domain}/`,
        pages: [
          { url: `https://${domain}/`, status: 200, ms: 182, bytes: 48_200, title: "Home", notes: [] },
          { url: `https://${domain}/about/`, status: 200, ms: 1240, bytes: 51_900, title: "About us", notes: ["No meta description.", "Slow: answered in 1240 ms."] },
          { url: `https://${domain}/shop/`, status: 200, ms: 410, bytes: 612_000, title: null, notes: ["No <title>.", "3 images without alt text.", "Heavy: 597 KB of HTML."] },
        ],
        broken: [{ url: `https://${domain}/old-offer/`, on: `https://${domain}/`, status: 404, error: null }],
        cut: false,
        exported: null,
        files: 0,
      };
    },
    siteExportStatic: async (domain, dest) => {
      await new Promise((r) => setTimeout(r, 900));
      return { start: `https://${domain}/`, pages: [], broken: [], cut: false, exported: dest, files: 48 };
    },
    onSiteCheckProgress: async () => () => {},
    agentsWrite: async (domain) => {
      notesOf(domain);
      notesBySite[domain].agents = true;
      return `C:\\Users\\you\\Sites\\${domain.split(".")[0]}\\AGENTS.md`;
    },
    aiRules: async () => aiRulesText,
    remoteStatus: async () => remote,
    remoteSet: async (on) => {
      await new Promise((r) => setTimeout(r, 500));
      remote = { ...remote, on, connected: on, since: on ? new Date().toISOString() : null };
      return remote;
    },
    remoteCode: async (kind) => ({
      code: "K7QM-29XD",
      kind,
      expires_in: 600,
      phone_url: "https://stackyard-cloud.ljamov.workers.dev/app#pair=K7QM-29XD",
      mcp_url: "https://stackyard-cloud.ljamov.workers.dev/mcp",
      qr: kind === "phone" ? mockQr() : null,
    }),
    remoteTokens: async () => ({ tokens: remoteTokens, connected: remote.connected, mcp_url: "https://stackyard-cloud.ljamov.workers.dev/mcp", phone_url: "https://stackyard-cloud.ljamov.workers.dev/app" }),
    remoteRevoke: async (id) => {
      remoteTokens = remoteTokens.filter((t) => t.id !== id);
      return { tokens: remoteTokens, connected: remote.connected, mcp_url: "https://stackyard-cloud.ljamov.workers.dev/mcp", phone_url: "https://stackyard-cloud.ljamov.workers.dev/app" };
    },
    agentStates: async () => {},
    aiModels: async () => aiModelList,
    aiModelPull: async (name) => {
      for (let done = 0; done <= 10; done += 2) {
        aiModelListeners.forEach((h) => h({ name, status: done < 10 ? "pulling" : "success", total: 2e9, completed: done * 2e8 }));
        await new Promise((r) => setTimeout(r, 250));
      }
      aiModelList = [...aiModelList, { name: name.includes(":") ? name : `${name}:latest`, size: 2e9, modified_at: new Date().toISOString() }];
      return aiModelList;
    },
    aiModelRemove: async (name) => {
      aiModelList = aiModelList.filter((m) => m.name !== name);
      return aiModelList;
    },
    onAiModelProgress: async (handler) => {
      aiModelListeners.add(handler);
      return () => aiModelListeners.delete(handler);
    },
    updateAllCheck: async () => {
      await new Promise((r) => setTimeout(r, 600));
      return {
        checked: 6,
        failed: [],
        pending: [
          { kind: "runtime", id: "php", version: "8.4", name: "PHP 8.4", installed: "8.4.26", newest: "8.4.27" },
          { kind: "runtime", id: "node", version: "22", name: "Node.js 22", installed: "22.23.3", newest: "22.24.0" },
          { kind: "service", id: "mysql", version: "8.4", name: "MySQL", installed: "8.4.6", newest: "8.4.7" },
        ],
      };
    },
    updateAllRun: async (items) => {
      for (const i of items) {
        const key = `${i.kind}/${i.id}/${i.version}`;
        for (let done = 0; done <= 10; done += 5) {
          updateAllListeners.forEach((h) => h({ key, state: "working", step: { step: "downloading", done: done * 1e6, total: 10e6 } }));
          await new Promise((r) => setTimeout(r, 200));
        }
        updateAllListeners.forEach((h) => h({ key, state: "done" }));
      }
      return { updated: items.map((i) => `${i.kind}/${i.id}/${i.version}`), failed: [] };
    },
    onUpdateAllProgress: async (handler) => {
      updateAllListeners.add(handler);
      return () => updateAllListeners.delete(handler);
    },
    aiRulesSave: async (text, apply) => {
      aiRulesText = text.trim() ? `${text.trim()}\n` : "";
      return apply ? 6 : 2;
    },
    previewNotes: async (domain) => notesOf(domain),
    previewNotesSave: async (domain, requests) => {
      notesOf(domain);
      notesBySite[domain].requests = requests.map((r) => ({ ...r, text: r.text.replace(/[\r\n]+/g, " ").trim() }));
      return notesOf(domain);
    },
    customServices: async () => customServices,
    customServiceAction: async (id, action) => {
      customServices = customServices.map((c) =>
        c.id === id ? { ...c, state: action === "stop" ? { state: "stopped" } : { state: "running", pid: 4242 } } : c,
      );
      return customServices;
    },
    customServiceLog: async () => ["MinIO Object Storage Server", "API: http://127.0.0.1:9000", "WebUI: http://127.0.0.1:9001"],
    openCustomServicesFolder: async () => "C:\\Users\\you\\AppData\\Roaming\\Stackyard\\services.d",
    moveInFind: async () => {
      const server = { mysqld: "C:\\xampp\\mysql\\bin\\mysqld.exe", data: "C:\\xampp\\mysql\\data", passwords: [""] };
      return [
        {
          tool: "xampp",
          root: "C:\\xampp",
          sites: [
            { tool: "xampp", name: "old-shop", path: "C:\\xampp\\htdocs\\old-shop", database: "old_shop", server, sqlite: false },
            { tool: "xampp", name: "blog", path: "C:\\xampp\\htdocs\\blog", database: "blog", server, sqlite: false },
          ],
          taken: [null, "blog.stack is taken"],
        },
        {
          tool: "studio",
          root: "C:\\Users\\you\\Studio",
          sites: [{ tool: "studio", name: "notes", path: "C:\\Users\\you\\Studio\\notes", database: null, server: null, sqlite: true }],
          taken: [null],
        },
      ];
    },
    moveInBring: async (list) => {
      await new Promise((r) => setTimeout(r, 1200));
      return {
        added: list.map((x) => `${x.name}.stack`),
        databases: list.filter((x) => x.database).map((x) => ({ from: x.database!, name: x.database!, tables: 12, rows: 4_812, mismatched: [] })),
        problems: [],
      };
    },
    onMoveInProgress: async () => () => {},
    workspaceDefaultName: async () => "stackyard-workspace-2026-11-30.zip",
    exportWorkspace: async () => {
      await new Promise((r) => setTimeout(r, 1200));
      return PREVIEW_WORKSPACE;
    },
    inspectWorkspace: async () => PREVIEW_WORKSPACE,
    importWorkspace: async (_path, choice) => {
      await new Promise((r) => setTimeout(r, 1200));
      const here = new Set(sites.map((x) => x.domain));
      return {
        added: choice.sites.filter((d) => !here.has(d)),
        skipped: choice.sites.filter((d) => here.has(d)).map((d) => [d, "a site with this address is here already"] as [string, string]),
        notes: [],
        settings_replaced: choice.settings,
      };
    },
    onWorkspaceProgress: async () => () => {},
    webhookStatus: async () => hooks,
    webhookSwitch: async (on) => {
      hooks = { ...hooks, on, url: on ? "http://127.0.0.1:8787" : null, public_url: on ? hooks.public_url : null };
      if (on && hooks.requests.length === 0) {
        hooks = {
          ...hooks,
          requests: [
            {
              id: 1,
              at: Date.now() - 90_000,
              method: "POST",
              path: "/stripe/webhook",
              headers: [
                ["Content-Type", "application/json"],
                ["Stripe-Signature", "t=1764460800,v1=5257a869e7ecebeda32affa62cdca3fa51cad7e77a0e56ff536d0ce8e108d8bd"],
              ],
              body: '{"id":"evt_1","type":"checkout.session.completed","data":{"object":{"amount_total":2500}}}',
              size: 88,
              reply: { status: 200, body: "ok", error: null },
            },
          ],
        };
      }
      return hooks;
    },
    webhookSetForward: async (forward) => {
      hooks = { ...hooks, forward: forward.trim().replace(/\/+$/, "") };
      return hooks;
    },
    webhookRequest: async (id) => {
      const found = hooks.requests.find((h) => h.id === id);
      if (!found) throw new Error(`no request #${id}`);
      return found;
    },
    webhookReplay: async (id) => {
      if (!hooks.forward) throw new Error("set a forward address first, e.g. https://shop.stack");
      const reply = { status: 200, body: "ok", error: null };
      hooks = { ...hooks, requests: hooks.requests.map((h) => (h.id === id ? { ...h, reply } : h)) };
      return reply;
    },
    webhookClear: async () => {
      hooks = { ...hooks, requests: [] };
      return hooks;
    },
    webhookPublic: async (on) => {
      await new Promise((r) => setTimeout(r, 900));
      hooks = { ...hooks, public_url: on ? "https://quiet-river-hooks-example.trycloudflare.com" : null };
      return hooks;
    },
    onWebhooksChanged: async () => () => {},
    workerLog: async (_domain, name) =>
      name === "Queue"
        ? ["   INFO  Processing jobs from the [default] queue.", "  2026-11-29 23:04:11 App\\Jobs\\SendInvoice ........ RUNNING", "  2026-11-29 23:04:12 App\\Jobs\\SendInvoice ........ 412.08ms DONE"]
        : [],
    phpSettings: async (version) => previewPhp(version),
    setPhpSetting: async (version, c) => {
      const s = previewPhp(version);
      if (c.kind === "limit") s.limits = s.limits.map((l) => (l.key === c.key ? { ...l, value: c.value } : l));
      if (c.kind === "opcache") s.opcache = c.on;
      if (c.kind === "extension") s.extensions = s.extensions.map((x) => (x.name === c.name ? { ...x, on: c.on } : x));
      if (c.kind === "xdebug") s.xdebug = { ...s.xdebug, on: c.on, mode: c.mode ?? s.xdebug.mode };
      phpPreview[version] = s;
      return s;
    },
    addXdebug: async (version) => {
      const s = previewPhp(version);
      s.xdebug = { ...s.xdebug, installed: true };
      return s;
    },
    dumpsList: async (host) => (dumpsCatching ? previewDumps.filter((d) => !host || d.host === host) : []),
    dumpsClear: async () => {
      previewDumps = [];
    },
    dumpsCatching: async () => dumpsCatching,
    dumpsSetCatching: async (on) => {
      dumpsCatching = on;
      return on;
    },
    aiApps: async () => aiApps,
    addToAiApp: async (id) => {
      aiApps = aiApps.map((a) => (a.id === id ? { ...a, added: true, outdated: false } : a));
      return aiApps.find((a) => a.id === id)!;
    },
    removeFromAiApp: async (id) => {
      aiApps = aiApps.map((a) => (a.id === id ? { ...a, added: false } : a));
      return aiApps.find((a) => a.id === id)!;
    },
    addToAllAiApps: async () => {
      aiApps = aiApps.map((a) => (a.found ? { ...a, added: true, outdated: false } : a));
      return aiApps;
    },
    doctorCheck: async () => {
      await new Promise((r) => setTimeout(r, 300));
      return doctor;
    },
    debugBundle: async () => {
      await new Promise((r) => setTimeout(r, 600));
      return "C:\\Users\\you\\Downloads\\stackyard-debug-1764460800.zip";
    },
    doctorFix: async (id) => {
      doctor = doctor.map((c) => (c.fix?.id === id ? { ...c, level: "ok", fix: null, detail: "" } : c));
      return "Done";
    },
    setSleepSettings: async (minutes, keep_databases, keep_php) => {
      sleep = { ...sleep, minutes, keep_databases, keep_php };
      return sleep;
    },
    markDefenderExclusionsAdded: async () => {
      defender = { ...defender, missing: { paths: [], processes: [] }, command: "" };
      return defender;
    },
    terminalStatus: async () => terminal,
    setTerminal: async (on) => {
      terminal = { ...terminal, on, places: on ? ["~/.zshrc"] : [] };
      return terminal;
    },
    takeTrayAction: async () => null,
    onTrayAction: async () => () => {},
    // One sample card, shown when the preview is opened with #approval.
    waitingApprovals: async () =>
      location.hash === "#approval"
        ? [{ id: "a1", tool: "change_database", title: "Change a database", summary: "shop: DELETE FROM wp_posts WHERE post_status = 'trash'", client: "Claude Code" }]
        : [],
    answerApproval: async () => {},
    onApprovals: async () => () => {},
    onSitesChanged: async (handler) => {
      // Its own entry each time, as with the app's events, even for the same function.
      const entry = () => handler();
      sitesHandlers.add(entry);
      return () => sitesHandlers.delete(entry);
    },
    // The preview has no shell: the terminal answers a few commands from the
    // sample data and repeats anything else.
    consoleOpen: async (folder, label, shell, _cols, _rows, window = null) => {
      const id = ++consoleCount;
      const info = { id, folder, label, shell: shell ?? "powershell", window };
      consoles.set(id, info);
      if (window) setTimeout(() => placedHandlers.forEach((h) => h(info)), 0);
      consoleLine[id] = "";
      const prompt = `\x1b[38;5;214m${label ?? "~"}\x1b[0m \x1b[2m$\x1b[0m `;
      const welcome =
        "\x1b[1mStackyard terminal\x1b[0m \x1b[2m(browser preview: try \x1b[0mstackyard status\x1b[2m, \x1b[0mphp -v\x1b[2m or \x1b[0mhelp\x1b[2m)\x1b[0m\r\n" +
        "Docs: https://github.com/ljamov/Stackyard\r\n";
      setTimeout(() => consoleSend(id, welcome + prompt), 50);
      consolePrompt[id] = prompt;
      return { id, broken: [] };
    },
    consoleWrite: async (id, data) => {
      for (const ch of data) {
        if (ch === "\r") {
          const typed = consoleLine[id];
          consoleLine[id] = "";
          const reply = typed.trim() ? consoleReply(typed.trim()) : [];
          if (/^(claude|codex|gemini)\b/.test(typed.trim())) agentConsoles.add(id);
          consoleSend(id, `\r\n${reply.map((l) => `${l}\r\n`).join("")}${consolePrompt[id]}`);
        } else if (ch === "\u007f") {
          if (consoleLine[id]) {
            consoleLine[id] = consoleLine[id].slice(0, -1);
            consoleSend(id, "\b \b");
          }
        } else if (ch >= " ") {
          consoleLine[id] += ch;
          consoleSend(id, ch);
        }
      }
    },
    consoleResize: async () => {},
    consoleClose: async (id) => {
      consoles.delete(id);
      closedHandlers.forEach((h) => h(id));
    },
    consoleShells: async () => [
      { id: "powershell", name: "Windows PowerShell" },
      { id: "pwsh", name: "PowerShell 7" },
      { id: "cmd", name: "Command Prompt" },
      { id: "gitbash", name: "Git Bash" },
    ],
    consoleList: async () => [...consoles.values()],
    consoleHistory: async (id) => {
      const info = consoles.get(id);
      if (!info) return { text: "", seq: 0 };
      if (consolePrompt[id] === undefined) {
        consoleLine[id] = "";
        consolePrompt[id] = `\x1b[38;5;214m${info.label ?? "~"}\x1b[0m \x1b[2m$\x1b[0m `;
      }
      return { text: `\x1b[1mStackyard terminal\x1b[0m\r\n${consolePrompt[id]}`, seq: consoleSeq };
    },
    consoleBusy: async (id) => (agentConsoles.has(id) ? "node" : null),
    consolePlace: async (id, window) => {
      const info = consoles.get(id);
      if (!info) return;
      const moved = { ...info, window };
      consoles.set(id, moved);
      placedHandlers.forEach((h) => h(moved));
    },
    consoleWindow: async () => {},
    consoleDrop: async () => {},
    openLink: async (url) => void window.open(url, "_blank", "noopener"),
    onConsolePlaced: async (handler) => {
      const entry = (info: ConsoleInfo) => handler(info);
      placedHandlers.add(entry);
      return () => void placedHandlers.delete(entry);
    },
    onConsoleClosed: async (handler) => {
      const entry = (id: number) => handler(id);
      closedHandlers.add(entry);
      return () => void closedHandlers.delete(entry);
    },
    onConsoleOutput: async (handler) => {
      consoleOut.add(handler);
      return () => void consoleOut.delete(handler);
    },
    onConsoleExit: async () => () => {},
    updateStatus: async () => update,
    checkForUpdate: async () => {
      await new Promise((r) => setTimeout(r, 600));
      update = {
        ...update,
        checked_at: Date.now(),
        available: {
          version: "0.2.0",
          notes: "- Databases screen: browse tables and run SQL.\n- Task scheduler.\n- Disk space in Settings.",
        },
      };
      return update;
    },
    installUpdate: async () => {
      update = { ...update, installing: true };
    },
    seenWhatsNew: async () => {
      update = { ...update, just_updated: false };
      return update;
    },
    setBetaUpdates: async (on) => {
      update = { ...update, beta: on, checked_at: Date.now() };
      return update;
    },
    rollBackUpdate: async () => {
      update = { ...update, installing: true };
    },
    onUpdateAvailable: async () => () => {},
    onUpdateProgress: async () => () => {},
    listLogs: async () => [
      { id: "caddy", name: "Caddy", size: 48_213, modified: Date.now() },
      { id: "mysql", name: "MySQL", size: 9_120, modified: Date.now() - 600_000 },
      { id: "php-8.4", name: "PHP 8.4", size: 2_048, modified: Date.now() - 60_000 },
    ],
    readLog: async (id, from) => {
      const at = () => new Date().toISOString();
      if (from === null) {
        logTicks[id] = 0;
        return {
          lines: [
            `${at()} [info] ${id} started`,
            `${at()} [info] listening on 127.0.0.1`,
            `${at()} [warn] certificate for blog.stack expires in 6 days`,
            `${at()} [error] upstream php-8.4 refused the connection`,
            `${at()} [info] GET https://blog.stack/ 200 12ms`,
            `${at()} [info] GET https://blog.stack/wp-json/wp/v2/posts?page=2 200 31ms`,
            `${at()} [info] GET https://blog.stack/wp-json/wp/v2/posts?page=3 200 28ms`,
            `${at()} [info] GET https://blog.stack/wp-json/wp/v2/posts?page=4 200 35ms`,
          ],
          offset: 8,
          reset: false,
        };
      }
      logTicks[id] = (logTicks[id] ?? 0) + 1;
      const lines = logTicks[id] % 2 ? [`${at()} [info] GET https://shop.stack/api/cart 200 ${logTicks[id]}ms`] : [];
      return { lines, offset: from + lines.length, reset: false };
    },
    clearLogs: async () => 3,
    clearLog: async () => true,
    dbServers: async () => ["mysql", "postgres"],
    dbServer: async (server) =>
      server === "postgres"
        ? { server: { id: "postgres", name: "PostgreSQL 18", version: "18.0" }, problem: null }
        : { server: { id: "mysql", name: "MySQL 8.4", version: "8.4.6" }, problem: null },
    dbList: async (server) => (server === "postgres" ? pgDbs : dbs),
    dbCreate: async (name, server) => {
      if (!/^[A-Za-z0-9_-]{1,64}$/.test(name)) throw "use letters, digits, _ and - for database names (up to 64)";
      const list = server === "postgres" ? pgDbs : dbs;
      if (list.some((d) => d.name === name)) throw `Can't create database '${name}'; database exists`;
      const next = [...list, { name, tables: 0, size: 0 }].sort((a, b) => a.name.localeCompare(b.name));
      if (server === "postgres") pgDbs = next;
      else dbs = next;
      return next;
    },
    dbDrop: async (name, server) => {
      if (server === "postgres") return (pgDbs = pgDbs.filter((d) => d.name !== name));
      dbs = dbs.filter((d) => d.name !== name);
      return dbs;
    },
    dbTables: async (database) =>
      database === "analytics"
        ? [
            { name: "events", rows: 182_400, size: 7_340_032, kind: "BASE TABLE" },
            { name: "reports.daily", rows: 365, size: 65_536, kind: "BASE TABLE" },
          ]
        : database === "shop"
        ? [
            { name: "customers", rows: 1250, size: 196608, kind: "BASE TABLE" },
            { name: "orders", rows: 8730, size: 1572864, kind: "BASE TABLE" },
            { name: "order_totals", rows: 0, size: 0, kind: "VIEW" },
          ]
        : database === "blog"
          ? [
              { name: "comments", rows: 312, size: 81920, kind: "BASE TABLE" },
              { name: "posts", rows: 48, size: 262144, kind: "BASE TABLE" },
              { name: "users", rows: 6, size: 16384, kind: "BASE TABLE" },
            ]
          : [],
    dbBrowse: async (_db, table, offset, limit) => ({
      columns: ["id", "name", "email", "created_at", "note"],
      rows: Array.from({ length: Math.min(limit, 42) }, (_, i) => [
        String(offset + i + 1),
        `${table === "orders" ? "Order" : "Customer"} ${offset + i + 1}`,
        `person${offset + i + 1}@example.com`,
        "2026-10-14 22:05:09",
        i % 3 === 0 ? null : "Leaves the parcel with the neighbour when nobody is home",
      ]),
      truncated: false,
    }),
    dbCreateWithLogin: async (name, server) => {
      if (!/^[A-Za-z0-9_-]{1,64}$/.test(name)) throw "use letters, digits, _ and - for database names (up to 64)";
      const next = [...(server === "postgres" ? pgDbs : dbs), { name, tables: 0, size: 0 }].sort((a, b) => a.name.localeCompare(b.name));
      if (server === "postgres") pgDbs = next;
      else dbs = next;
      return { database: name, user: name, password: "3f9a1c7e5b2d8a64e0c1f2b9", host: "127.0.0.1", port: server === "postgres" ? 5432 : 3306, kind: server === "postgres" ? "postgres" : "mysql" };
    },
    dbRun: async (db, sql, changes, server) => {
      if (!changes && !/^\s*(select|show|describe|desc|explain|with)\b/i.test(sql)) throw new Error("this changes the database; switch on Allow changes to run it");
      void db;
      void server;
      return [{ columns: ["id", "total"], rows: [["1", "9.99"], ["2", null]], truncated: false }];
    },
    dbExportCsv: async () => 42,
    dbImportCsv: async () => 10,
    dbScheduleBackup: async (database) => `Back up ${database} every night`,
    dbQuery: async (_db, sql) => {
      if (!/select/i.test(sql)) return [];
      if (/selec\b/i.test(sql)) throw "You have an error in your SQL syntax";
      return [{ columns: ["id", "total"], rows: [["1", "9.99"], ["2", null]], truncated: false }];
    },
    dbBackup: async (database, server = "mysql") => {
      const file = `${database}-20261015-001500${server === "postgres" ? ".pg" : ""}.sql.gz`;
      backups = [{ server, database, file, size: 48213, created: Date.now() }, ...backups];
      return backups;
    },
    dbBackups: async () => backups,
    dbRestore: async (_db, _file, _into, server) => (server === "postgres" ? pgDbs : dbs),
    dbRemoveBackup: async (database, file) => {
      backups = backups.filter((b) => !(b.database === database && b.file === file));
      return backups;
    },
    openDbBackups: async () => {},
    cleanupScan: async () => {
      await new Promise((r) => setTimeout(r, 400));
      const items = cleanup;
      return {
        usage: [
          { name: "Runtimes", size: 412_000_000 },
          { name: "Services", size: 655_000_000 },
          { name: "Service data", size: 188_000_000 },
          { name: "Downloads", size: 31_500_000 },
          { name: "Logs", size: 6_200_000 },
        ].sort((a, b) => b.size - a.size),
        total: 1_292_700_000,
        items,
      };
    },
    cleanupRun: async (ids) => {
      const done = cleanup.filter((i) => ids.includes(i.id));
      cleanup = cleanup.filter((i) => !ids.includes(i.id) || i.id === "logs");
      return { freed: done.reduce((n, i) => n + i.size, 0), cleaned: done.map((i) => i.title), problems: [] };
    },
    mcpStatus: async () => mcp,
    setMcpAskFirst: async (on) => (mcp = { ...mcp, ask_first: on }),
    setMcpTool: async (name, allowed) => {
      mcp = {
        ...mcp,
        tools: mcp.tools.map((t) => ((t.name === name || name === "all") && t.action ? { ...t, allowed } : t)),
      };
      return mcp;
    },
    listTasks: async () => tasks,
    addTask: async (input) => {
      const preview = samplePreview(input.schedule);
      if (!input.name.trim()) throw "give the task a name";
      if (!input.command.trim()) throw "enter the command to run";
      if (tasks.some((t) => t.name.toLowerCase() === input.name.trim().toLowerCase()))
        throw `a task called ${input.name} already exists`;
      const id = Math.random().toString(36).slice(2, 10).padEnd(8, "x");
      tasks = [...tasks, task(id, { ...input, name: input.name.trim() }, preview, null)];
      return tasks;
    },
    updateTask: async (id, input) => {
      const preview = samplePreview(input.schedule);
      tasks = tasks.map((t) => (t.id === id ? task(id, input, preview, t.last) : t));
      return tasks;
    },
    setTaskEnabled: async (id, enabled) => {
      tasks = tasks.map((t) => (t.id === id ? { ...t, enabled, next_run: enabled ? t.next_run ?? Date.now() + 60_000 : null } : t));
      return tasks;
    },
    removeTask: async (id) => {
      tasks = tasks.filter((t) => t.id !== id);
      return tasks;
    },
    runTask: async (id) => {
      const started = Date.now();
      tasks = tasks.map((t) => (t.id === id ? { ...t, running_since: started } : t));
      setTimeout(() => {
        tasks = tasks.map((t) =>
          t.id === id
            ? {
                ...t,
                running_since: null,
                last: { started, took_ms: 1200, outcome: "succeeded", exit_code: 0, message: null, by_hand: true },
              }
            : t,
        );
      }, 1500);
      return tasks;
    },
    stopTask: async (id) => {
      tasks = tasks.map((t) => (t.id === id ? { ...t, running_since: null } : t));
      return tasks;
    },
    previewSchedule: async (schedule) => samplePreview(schedule),
    taskLog: async (id) => {
      const t = tasks.find((x) => x.id === id);
      return t?.last
        ? [`--- 2026-10-14 22:05 ${t.name} started on schedule: ${t.command} ---`, "INFO  Running scheduled tasks.", "--- finished with exit code 0 after 0.4 s ---"]
        : [];
    },
    remoteConnections: async (site) => ({
      connections: remotes.filter((c) => c.site === site),
      secret_store: "Windows Credential Manager",
    }),
    remoteSave: async (id, input) => {
      const { password, ...rest } = input;
      const port = input.port ?? (input.protocol === "sftp" ? 22 : 21);
      const saved: RemoteConnection = {
        ...rest,
        port,
        id: id ?? Math.random().toString(36).slice(2, 10),
        has_password: password === null ? (remotes.find((c) => c.id === id)?.has_password ?? false) : password !== "",
        busy: false,
        server_key: null,
      };
      remotes = id ? remotes.map((c) => (c.id === id ? saved : c)) : [...remotes, saved];
      return { connections: remotes.filter((c) => c.site === input.site), secret_store: "Windows Credential Manager" };
    },
    remoteRemove: async (id) => {
      const site = remotes.find((c) => c.id === id)?.site ?? "";
      remotes = remotes.filter((c) => c.id !== id);
      return { connections: remotes.filter((c) => c.site === site), secret_store: "Windows Credential Manager" };
    },
    remoteTrust: async (id, fingerprint) => {
      remotes = remotes.map((c) => (c.id === id ? { ...c, server_key: fingerprint } : c));
      const site = remotes.find((c) => c.id === id)?.site ?? "";
      return { connections: remotes.filter((c) => c.site === site), secret_store: "Windows Credential Manager" };
    },
    remoteTest: async (id) => {
      await new Promise((r) => setTimeout(r, 600));
      const c = remotes.find((x) => x.id === id);
      if (c?.protocol === "ftps" && !c.server_key)
        return {
          start_dir: null,
          error: "the server's certificate is not trusted (invalid peer certificate: UnknownIssuer); if this is your server, trust certificate SHA256:3F:A0:…",
          certificate: "SHA256:3F:A0:11:9C",
          key_changed: false,
        };
      return { start_dir: `/home/${c?.user ?? "user"}`, error: null, certificate: null, key_changed: false };
    },
    remoteCheck: async (id) => {
      await new Promise((r) => setTimeout(r, 900));
      return previewCheck(remotes.find((x) => x.id === id)?.host ?? "203.0.113.10");
    },
    remoteBrowse: async (id, dir) => {
      const c = remotes.find((x) => x.id === id);
      const root = c?.remote_dir || "/home/master/applications/app/public_html";
      const at = dir ?? root;
      const rel = at === root ? "" : at.startsWith(`${root}/`) ? at.slice(root.length + 1) : null;
      const entries: RemoteEntry[] = rel === null ? [] : (PREVIEW_SERVER[rel] ?? []);
      return { dir: at, root, entries };
    },
    remotePlan: async (id, direction, compare, del, paths) => {
      const folders = ["", "wp-content", "wp-content/themes", "wp-includes"];
      for (const side of ["local", "server"] as const) {
        for (let i = 0; i < 4; i++) {
          const expected = side === "server" ? 160 : null;
          remoteHandlers.forEach((h) => h({ id, step: "scanning", side, folder: folders[i], found: i * 40, expected }));
          await new Promise((r) => setTimeout(r, side === "server" ? 700 : 150));
        }
      }
      const copy = direction === "upload" ? "upload" : "download";
      const files: PlannedFile[] = paths
        ? paths.map((p) => ({ path: p, action: copy, reason: "picked", size: 2_048 }))
        : [
            ...(compare === "missing"
              ? []
              : [
                  { path: "index.php", action: copy, reason: "changed", size: 412 } as PlannedFile,
                  { path: "wp-content/themes/site/style.css", action: copy, reason: "changed", size: 18_400 } as PlannedFile,
                ]),
            { path: "wp-content/uploads/2026/10/hero.jpg", action: copy, reason: "new", size: 482_000 },
            ...(del
              ? [{ path: "old-page.html", action: direction === "upload" ? "delete-remote" : "delete-local", reason: "extra", size: 900 } as PlannedFile]
              : []),
          ];
      const ignored = paths ? [] : [".claude", ".git", "node_modules", "wp-content/debug.log"];
      return { direction, files, bytes: files.reduce((n, f) => n + (f.action.startsWith("delete") ? 0 : f.size), 0), unchanged: 1_204, kept_apart: [], ignored };
    },
    remoteRun: async (id, files) => {
      for (const [index, f] of files.entries()) {
        for (const part of [0, 0.5, 1]) {
          remoteHandlers.forEach((h) => h({ id, step: "transfer", index, total: files.length, path: f.path, done: f.size * part, size: f.size }));
          await new Promise((r) => setTimeout(r, 150));
        }
      }
      const ups = files.filter((f) => f.action === "upload" || f.action === "delete-remote");
      let backup: string | undefined;
      if (ups.length) {
        backup = String(Date.now());
        previewBackups[id] = [
          {
            id: backup,
            at: Math.floor(Date.now() / 1000),
            connection: id,
            replaced: ups.filter((f) => f.reason !== "new" && f.action === "upload").map((f) => f.path),
            added: ups.filter((f) => f.reason === "new").map((f) => f.path),
            deleted: ups.filter((f) => f.action === "delete-remote").map((f) => f.path),
            not_kept: [],
            bytes: 4096,
          },
          ...(previewBackups[id] ?? []),
        ].slice(0, 10);
      }
      return { done: files.length, bytes: files.reduce((n, f) => n + f.size, 0), failed: [], stopped: false, backup };
    },
    remoteBackups: async (id) => previewBackups[id] ?? [],
    remoteWatchCheck: async (id) => {
      const n = (previewWatch[id] = (previewWatch[id] ?? -1) + 1);
      if (n === 0) return { saved: [], gone: [], started: true };
      // A save every few looks, as if someone were editing the theme.
      return n % 3 === 1
        ? { saved: [{ path: "wp-content/themes/shop/style.css", action: "upload", reason: "changed", size: 18_432 }], gone: [], started: false }
        : { saved: [], gone: [], started: false };
    },
    remoteWatchStop: async (id) => {
      delete previewWatch[id];
    },
    remoteUndo: async (id, backup) => {
      await new Promise((r) => setTimeout(r, 600));
      const b = (previewBackups[id] ?? []).find((x) => x.id === backup);
      previewBackups[id] = (previewBackups[id] ?? []).filter((x) => x.id !== backup);
      return { done: b ? b.replaced.length + b.added.length + b.deleted.length : 0, bytes: 0, failed: [], stopped: false };
    },
    remoteForgetBackup: async (id, backup) => {
      previewBackups[id] = (previewBackups[id] ?? []).filter((x) => x.id !== backup);
      return previewBackups[id];
    },
    remoteStop: async () => {},
    uploadIgnore: async (site) => previewIgnore(site),
    setUploadIgnore: async (list, site) => {
      ignoreAll = list;
      return previewIgnore(site);
    },
    siteGitignore: async () => ["vendor", "storage/logs", "*.cache", "node_modules"],
    setSiteUploadIgnore: async (site, list) => {
      ignoreSites[site] = list;
      return previewIgnore(site);
    },
    remoteLocalFolder: async () => "C:\\stackyard\\www\\blog",
    remoteCompareFile: async (_id, path) => {
      await new Promise((r) => setTimeout(r, 300));
      const server = Array.from({ length: 40 }, (_, i) => `/* ${path} line ${i + 1} */`);
      const local = [...server];
      local.splice(12, 1, "/* changed here */", "body { color: var(--text); }");
      local.splice(30, 2);
      local.push("/* added at the end */");
      return { local: local.join("\n"), server: server.join("\n"), local_size: 900, server_size: 880, binary: false, too_big: false };
    },
    remoteLocalList: async (_id, dir) => PREVIEW_LOCAL[dir.replace(/^\/+|\/+$/g, "")] ?? [],
    onRemoteProgress: async (handler) => {
      remoteHandlers.add(handler);
      return () => remoteHandlers.delete(handler);
    },
    pickFiles: async () => [],
    pickSaveFile: async (_title, name) => `/home/you/Downloads/${name}`,
    siteThumbnail: async (domain, refresh) => {
      const site = sites.find((s) => s.domain === domain);
      if (site?.framework === "WordPress") return `${import.meta.env.BASE_URL}preview/site.jpg`;
      if (refresh) {
        await new Promise((r) => setTimeout(r, 600));
        throw `No picture of ${domain}: start the web server (Caddy) first`;
      }
      return null;
    },
    siteDatabase: async (domain) => mockSiteDb(domain),
    siteDatabases: async () => {
      const all: Record<string, SiteDb> = {};
      for (const site of sites) {
        const db = mockSiteDb(site.domain);
        if (db) all[site.domain] = db;
      }
      return all;
    },
    siteSize: async (domain) => sizes[domain] ?? null,
    siteSizes: async () => ({ ...sizes }),
    // The sample sites came with no live-server paths.
    siteLivePaths: async () => ({ findings: [], leftovers: [], changed: [] }),
    sitesNeedingLivePathsFix: async () => [],
    checkSitePage: async () => ({ status: 200, ok: true, error: null, missing: null, millis: 840 }),
    fixLivePaths: async () => ({ changed: [], restarted: false, check: { status: 200, ok: true, error: null, missing: null, millis: 840 }, check_error: null }),
    undoLivePaths: async () => ({ restored: [], restarted: false }),
    measureSiteSize: async (domain) => {
      await new Promise((r) => setTimeout(r, 700));
      const site = sites.find((s) => s.domain === domain);
      const wordpress = site?.framework === "WordPress" || site?.framework === "WooCommerce";
      const part = (files: number, bytes: number, items = 0) => ({ files, bytes, items });
      const none = part(0, 0);
      const files = wordpress
        ? { core: part(3290, 6.4e7), themes: part(1840, 4.2e7, 3), plugins: part(21400, 3.1e8, 18), uploads: part(9800, 1.4e9), other: part(40, 2.0e6), skipped: part(900, 6.0e7), complete: true }
        : { core: none, themes: none, plugins: none, uploads: none, other: part(1240, 4.8e7), skipped: none, complete: true };
      const database_bytes = mockSiteDb(domain) ? 1.135e8 : null;
      const all = [files.core, files.themes, files.plugins, files.uploads, files.other, files.skipped].reduce((n, p) => n + p.bytes, 0);
      sizes[domain] = { wordpress, files, database: mockSiteDb(domain)?.database ?? null, database_bytes, total: all + (database_bytes ?? 0), measured: Math.floor(Date.now() / 1000) };
      return sizes[domain];
    },
    startSiteDatabase: async (domain) => {
      const db = mockSiteDb(domain);
      if (db?.service) {
        services = services.map((s) => (s.ports.includes(3306) && s.id !== db.service ? { ...s, state: "stopped" } : s) as Service);
        updateService(db.service, (s) => ({ ...s, state: "running", pid: (nextPid += 37) }) as Service);
      }
      return mockSiteDb(domain);
    },
    setSiteDatabaseAutostart: async (domain, on) => {
      if (on) autostart.add(domain);
      else autostart.delete(domain);
      return mockSiteDb(domain);
    },
    siteSettings: async (domain) => {
      const site = sites.find((s) => s.domain === domain);
      if (!site) throw `no site named ${domain}`;
      return {
        domain,
        tld: "." + domain.split(".").slice(1).join("."),
        https: site.https,
        settings: siteSettings[domain] ?? {},
        parked: site.parked,
        detected_root: site.root.startsWith(site.path) ? site.root.slice(site.path.length).replace(/^[\\/]+/, "") : "",
        detected_database: site.framework === "WordPress" ? { server: "mysql", name: site.name } : null,
        php: site.runtime.startsWith("PHP"),
        port: site.runtime.startsWith("PHP") || site.runtime === "Static" ? null : 3000,
        folder: site.path,
      };
    },
    saveSiteSettings: async (domain, tld, https, settings) => {
      const name = domain.split(".")[0];
      const next = `${name}${tld.startsWith(".") ? tld : "." + tld}`;
      if (next !== domain && sites.some((s) => s.domain === next)) throw `a site named "${next}" already exists`;
      delete siteSettings[domain];
      siteSettings[next] = settings;
      sites = sites.map((s) =>
        s.domain === domain
          ? {
              ...s,
              domain: next,
              https: https && !settings.no_address,
              address: !settings.no_address,
              url: settings.no_address ? `http://${name}.localhost` : `${https ? "https" : "http"}://${next}`,
              root: settings.root ? `${s.path}/${settings.root}` : s.root,
            }
          : s,
      );
      return { sites, domain: next };
    },
    siteBackups: async (domain) => siteBackups.filter((b) => b.site === domain),
    onSitePackProgress: async (handler) => {
      packHandlers.add(handler);
      return () => packHandlers.delete(handler);
    },
    backupSite: async (domain) => {
      await packSteps(domain);
      const backup: SiteBackup = {
        site: domain,
        file: `${domain}-${new Date().toISOString().replace(/\D/g, "").slice(0, 14)}.zip`,
        size: 18_400_000,
        created: Date.now(),
        database: domain.startsWith("blog") ? "blog" : null,
      };
      siteBackups = [backup, ...siteBackups];
      return { path: `~/stackyard/backups/sites/${domain}/${backup.file}`, size: backup.size, files: 1840, database: backup.database, warning: null };
    },
    restoreSite: async (domain) => {
      await packSteps(domain, "restore");
      const backup: SiteBackup = { site: domain, file: `${domain}-before-restore.zip`, size: 18_000_000, created: Date.now(), database: null };
      siteBackups = [backup, ...siteBackups];
      return { path: backup.file, size: backup.size, files: 1840, database: null, warning: null };
    },
    removeSiteBackup: async (domain, file) => {
      siteBackups = siteBackups.filter((b) => !(b.site === domain && b.file === file));
      return siteBackups.filter((b) => b.site === domain);
    },
    openSiteBackups: async () => {},
    openSiteFolder: async () => {},
    wpPackage: async (domain) => {
      const site = sites.find((s) => s.domain === domain);
      if (!site || !inWordPress(site.project.kind)) throw `${domain} is not a WordPress theme or plugin`;
      const slug = site.project.folder.split(/[\\/]/).pop() ?? site.name;
      const version = mockWpVersions.get(domain) ?? "0.1.0";
      return {
        slug,
        main_file: site.project.kind === "wordpress-theme" ? "style.css" : `${slug}.php`,
        name: site.name,
        version,
        builds: `${site.project.folder}\\dist`,
        old_wordpress: null,
      };
    },
    wpPackageSetVersion: async (domain, version) => {
      if (!/^[0-9A-Za-z][0-9A-Za-z.+_-]{0,31}$/.test(version.trim())) throw `"${version}" is not a version; use numbers and dots, like 1.2.0`;
      mockWpVersions.set(domain, version.trim());
      return mock.wpPackage(domain);
    },
    wpPackageBuild: async (domain) => {
      const p = await mock.wpPackage(domain);
      await new Promise((r) => setTimeout(r, 500));
      return { path: `${p.builds}\\${p.slug}-${p.version}.zip`, files: 5, bytes: 4812 };
    },
    openWpBuilds: async () => {},
    wpRemoveOldWordPress: async (domain) => mock.wpPackage(domain),
    changeSiteFolder: async (domain, path) => {
      if (!path.trim()) throw "choose a folder";
      sites = sites.map((s) => (s.domain === domain ? { ...s, path } : s));
      sitesChanged();
      return sites;
    },
    moveSite: async (domain, into) => {
      const site = sites.find((s) => s.domain === domain);
      if (!site) throw `no site named ${domain}`;
      const sep = into.includes("\\") ? "\\" : "/";
      const path = `${into.replace(/[\\/]+$/, "")}${sep}${site.path.split(/[\\/]/).pop()}`;
      const total = 48_000_000;
      for (let done = 0; done <= total; done += total / 8) {
        moveListeners.forEach((h) => h({ site: domain, done, total }));
        await new Promise((r) => setTimeout(r, 150));
      }
      sites = sites.map((s) => (s.domain === domain ? { ...s, path } : s));
      sitesChanged();
      return { sites, path, left_behind: null };
    },
    onSiteMoveProgress: async (handler) => {
      moveListeners.add(handler);
      return () => moveListeners.delete(handler);
    },
    openSiteInEditor: async () => {},
    codeEditors: async () => previewEditors(),
    setCodeEditor: async (id) => {
      previewEditor = id;
      return previewEditors();
    },
    exportSite: async (domain, dest) => {
      await packSteps(domain);
      return { path: dest, size: 18_400_000, files: 1840, database: domain.startsWith("blog") ? "blog" : null, warning: null };
    },
    inspectSiteFile: async () => ({
      name: "shop",
      domain: "shop.stack",
      runtime: "PHP 8.4",
      database: "shop",
      created: Date.now() - 3 * 86400_000,
      made_by: "0.5.0",
      folder: "/home/you/stackyard/www/shop",
    }),
    importSite: async (path, name) => {
      await packSteps(path, "import");
      const site = sample(name || "shop-copy", "PHP 8.4", "Laravel", false);
      if (sites.some((s) => s.domain === site.domain)) throw `a site named "${site.domain}" already exists`;
      sites = [...sites, site];
      return { sites, domain: site.domain, warning: null };
    },
    shareStatus: async () => share,
    shareInstall: async () => {
      await new Promise((r) => setTimeout(r, 900));
      share = { ...share, cloudflared: "2026.10.1" };
      return share;
    },
    shareUninstall: async () => {
      share = { ...share, cloudflared: null, links: [] };
      return share;
    },
    onShareProgress: async (handler) => {
      shareHandlers.add(handler);
      return () => shareHandlers.delete(handler);
    },
    shareStart: async (domain, options) => {
      const send = (p: ShareProgress) => shareHandlers.forEach((h) => h(p));
      const provider = options?.provider ?? "cloudflare";
      if (!share.cloudflared && provider === "cloudflare") {
        for (let done = 0; done <= 38_000_000; done += 4_000_000) {
          send({ site: domain, step: "downloading", done, total: 38_000_000 });
          await new Promise((r) => setTimeout(r, 120));
        }
      }
      send({ site: domain, step: "connecting" });
      await new Promise((r) => setTimeout(r, 1500));
      const link: ShareLink = {
        site: domain,
        url: provider === "ssh" ? "https://4f2a9c1be7d3.lhr.life" : "https://seasonal-tiger-hold-example.trycloudflare.com",
        password: options?.password ?? "",
        expires: options?.minutes ? Date.now() + options.minutes * 60_000 : 0,
        provider,
      };
      share = { ...share, cloudflared: provider === "cloudflare" ? (share.cloudflared ?? "2026.10.1") : share.cloudflared, links: [...share.links.filter((l) => l.site !== domain), link] };
      return link;
    },
    shareVisits: async () => {
      const now = Date.now();
      const v = (i: number, method: string, uri: string, status: number, ms: number, bytes: number) => ({
        id: String(i),
        time: now - i * 7_000,
        method,
        uri,
        status,
        duration_ms: ms,
        size: bytes,
        ip: "203.0.113.24",
        headers: { "User-Agent": "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)", Accept: "text/html", "Accept-Language": "de-DE" },
      });
      return [v(1, "GET", "/", 200, 84, 18_400), v(2, "GET", "/build/assets/app.css", 200, 6, 32_100), v(3, "POST", "/api/cart", 201, 142, 512), v(4, "GET", "/checkout", 500, 310, 2_400), v(5, "GET", "/favicon.ico", 404, 3, 0)];
    },
    shareVisitsClear: async () => {},
    shareVisitReplay: async () => ({ status: 200, body: "", error: null }),
    shareStop: async (domain) => {
      share = { ...share, links: share.links.filter((l) => l.site !== domain) };
      return share;
    },
    openShareLink: async () => {},
    gitStatus: async (site) => git[site] ?? { ...noGit },
    gitHistory: async (site) => {
      const current = git[site]?.branch ?? "main";
      const now = Math.floor(Date.now() / 1000);
      const c = (hash: string, parents: string[], subject: string, hoursAgo: number, refs: string[] = []): GitCommit => ({
        hash: hash.padEnd(40, "0"),
        parents: parents.map((p) => p.padEnd(40, "0")),
        subject,
        author: "You",
        time: now - hoursAgo * 3600,
        refs,
      });
      const head = (b: string) => (b === current ? `HEAD -> ${b}` : b);
      return {
        commits: [
          c("a7", ["a6"], "Sticky header on small screens", 2, [head("feature/menu")]),
          c("a6", ["a5", "b2"], "Merge branch 'fix/footer'", 5, [head("main"), "origin/main"]),
          c("b2", ["b1"], "Footer links open in the same tab", 7, ["fix/footer"]),
          c("a5", ["a4"], "New contact page", 9),
          c("b1", ["a4"], "Footer spacing", 26),
          c("a4", ["a3"], "Update WooCommerce to 9.4", 30, ["tag: v1.2"]),
          c("a3", [], "First version of the shop", 80),
        ],
        more: false,
        branches: [
          { name: "main", current: current === "main", remote: false, upstream: "origin/main" },
          { name: "feature/menu", current: current === "feature/menu", remote: false, upstream: null },
          { name: "fix/footer", current: current === "fix/footer", remote: false, upstream: null },
          { name: "origin/main", current: false, remote: true, upstream: null },
        ],
      };
    },
    gitSwitch: async (site, branch) => {
      git[site] = { ...(git[site] ?? noGit), branch: branch.replace(/^origin\//, "") };
      return git[site];
    },
    gitCreateBranch: async (site, branch) => {
      if (!branch.trim() || /\s/.test(branch)) throw `"${branch}" can't be a branch name`;
      git[site] = { ...(git[site] ?? noGit), branch: branch.trim(), upstream: null };
      return git[site];
    },
    installGit: async () => {
      await new Promise((r) => setTimeout(r, 800));
      return "tools/git/cmd/git.exe";
    },
    gitLink: async (site, url) => {
      git[site] = { ...noGit, repo: true, branch: "main", upstream: "origin/main", remote: url, identity: false, changes: [{ path: "index.php", kind: "modified" }] };
      return git[site];
    },
    gitFetch: async (site) => {
      git[site] = { ...(git[site] ?? noGit), behind: 2 };
      return git[site];
    },
    gitPull: async (site) => {
      git[site] = { ...(git[site] ?? noGit), behind: 0 };
      return git[site];
    },
    gitPush: async (site) => {
      git[site] = { ...(git[site] ?? noGit), ahead: 0 };
      return git[site];
    },
    gitCommit: async (site, message) => {
      if (!message.trim()) throw "write a short note about what changed";
      git[site] = { ...(git[site] ?? noGit), changes: [], ahead: (git[site]?.ahead ?? 0) + 1, identity: true };
      return git[site];
    },
  };
  return mock;
}

const siteSettings: Record<string, SiteSettings> = {
  "blog.stack": { env: { WP_ENVIRONMENT_TYPE: "local" }, php: { memory_limit: "1G" } },
};
let previewEditor: string | null = null;
function previewEditors(): CodeEditors {
  const list: CodeEditor[] = [
    { id: "vscode", name: "VS Code", installed: true },
    { id: "cursor", name: "Cursor", installed: true },
    { id: "windsurf", name: "Windsurf", installed: false },
    { id: "phpstorm", name: "PhpStorm", installed: false },
    { id: "webstorm", name: "WebStorm", installed: false },
    { id: "sublime", name: "Sublime Text", installed: true },
    { id: "zed", name: "Zed", installed: false },
    { id: "notepadpp", name: "Notepad++", installed: false },
  ];
  return { current: previewEditor ?? "vscode", chosen: previewEditor, list };
}

let siteBackups: SiteBackup[] = [
  { site: "blog.stack", file: "blog.stack-20261016-180000.zip", size: 21_300_000, created: Date.now() - 20 * 3600_000, database: "blog" },
];
let share: ShareStatus = { cloudflared: null, links: [], web_running: true };

const remoteHandlers = new Set<(p: RemoteProgress) => void>();
const previewWatch: Record<string, number> = {};
const previewBackups: Record<string, RemoteBackup[]> = {};
const AGO = (hours: number) => Math.floor(Date.now() / 1000 - hours * 3600);
const PREVIEW_SERVER: Record<string, RemoteEntry[]> = {
  "": [
    { name: "wp-admin", dir: true, size: 0, modified: AGO(900) },
    { name: "wp-content", dir: true, size: 0, modified: AGO(30) },
    { name: "wp-includes", dir: true, size: 0, modified: AGO(900) },
    { name: ".htaccess", dir: false, size: 812, modified: AGO(900) },
    { name: "index.php", dir: false, size: 405, modified: AGO(900) },
    { name: "old-page.html", dir: false, size: 900, modified: AGO(2000) },
    { name: "wp-config.php", dir: false, size: 3_120, modified: AGO(72) },
  ],
  "wp-content": [
    { name: "plugins", dir: true, size: 0, modified: AGO(30) },
    { name: "themes", dir: true, size: 0, modified: AGO(30) },
    { name: "uploads", dir: true, size: 0, modified: AGO(5) },
  ],
  "wp-content/themes": [{ name: "site", dir: true, size: 0, modified: AGO(30) }],
  "wp-content/themes/site": [
    { name: "functions.php", dir: false, size: 6_210, modified: AGO(30) },
    { name: "header.php", dir: false, size: 2_480, modified: AGO(4) },
    { name: "style.css", dir: false, size: 17_900, modified: AGO(30) },
  ],
};
const PREVIEW_LOCAL: Record<string, RemoteEntry[]> = {
  "": [
    { name: ".claude", dir: true, size: 0, modified: AGO(1) },
    { name: ".git", dir: true, size: 0, modified: AGO(1) },
    { name: "wp-admin", dir: true, size: 0, modified: AGO(900) },
    { name: "wp-content", dir: true, size: 0, modified: AGO(1) },
    { name: "wp-includes", dir: true, size: 0, modified: AGO(900) },
    { name: ".htaccess", dir: false, size: 812, modified: AGO(900) },
    { name: "CLAUDE.md", dir: false, size: 1_420, modified: AGO(2) },
    { name: "index.php", dir: false, size: 412, modified: AGO(3) },
    { name: "wp-config.php", dir: false, size: 3_480, modified: AGO(72) },
  ],
  "wp-content": [
    { name: "plugins", dir: true, size: 0, modified: AGO(30) },
    { name: "themes", dir: true, size: 0, modified: AGO(1) },
    { name: "uploads", dir: true, size: 0, modified: AGO(5) },
    { name: "debug.log", dir: false, size: 48_200, modified: AGO(1) },
  ],
  "wp-content/themes": [{ name: "site", dir: true, size: 0, modified: AGO(1) }],
  "wp-content/themes/site": [
    { name: "node_modules", dir: true, size: 0, modified: AGO(1) },
    { name: "checkout.php", dir: false, size: 9_200, modified: AGO(1) },
    { name: "functions.php", dir: false, size: 6_210, modified: AGO(30) },
    { name: "header.php", dir: false, size: 2_480, modified: AGO(20) },
    { name: "style.css", dir: false, size: 18_400, modified: AGO(1) },
  ],
};
const IGNORE_DEFAULTS = [".git", ".gitignore", ".github", "node_modules", ".cache", ".claude", ".skills", ".impeccable", ".cursor", ".codex", "CLAUDE.md", "AGENTS.md", ".vscode", ".idea", ".env", ".env.*", "*.pem", "*.log", ".DS_Store", "Thumbs.db"];
let ignoreAll: string[] | null = null;
const ignoreSites: Record<string, string[]> = {};
function previewIgnore(site: string | null): UploadIgnore {
  const all = ignoreAll ?? IGNORE_DEFAULTS;
  const own = site ? (ignoreSites[site] ?? []) : [];
  const off = own.filter((p) => p.startsWith("!")).map((p) => p.slice(1));
  const used = [...all.filter((p) => !off.includes(p)), ...own.filter((p) => !p.startsWith("!") && !all.includes(p))];
  return { defaults: IGNORE_DEFAULTS, all, changed: ignoreAll !== null, site: own, used };
}
let remotes: RemoteConnection[] = [
  {
    id: "k3m9q2xa",
    site: "blog.stack",
    name: "Cloudways",
    protocol: "sftp",
    host: "203.0.113.10",
    port: 22,
    user: "master_abc",
    key_file: null,
    remote_dir: "/home/master/applications/abcdefgh/public_html",
    local_dir: "",
    skip: [".git", "node_modules", ".DS_Store", "Thumbs.db", ".env"],
    server_key: "SHA256:n+vJBBzrXQJlMmY88FCv2Pks3lIHM7ZZTJAG00xMZMs",
    has_password: true,
    busy: false,
  },
];
const noGit: GitStatus = {
  installed: true,
  repo: false,
  root: null,
  branch: null,
  upstream: null,
  ahead: 0,
  behind: 0,
  remote: null,
  changes: [],
  more_changes: 0,
  identity: true,
};
const git: Record<string, GitStatus> = {
  "blog.stack": {
    ...noGit,
    repo: true,
    branch: "main",
    upstream: "origin/main",
    ahead: 1,
    remote: "https://github.com/you/blog.git",
    changes: [
      { path: "wp-content/themes/site/style.css", kind: "modified" },
      { path: "wp-content/themes/site/footer.php", kind: "new" },
    ],
  },
};

let update: UpdateStatus = {
  current: import.meta.env.VITE_APP_VERSION ?? "0.1.0",
  configured: true,
  checking: false,
  installing: false,
  available: null,
  checked_at: null,
  problem: null,
  whats_new: "- First release.",
  just_updated: false,
  beta: false,
  previous: "0.24.0",
};

let cleanup: CleanupItem[] = [
  {
    id: "downloads",
    title: "Leftover downloads",
    detail: "Archives from installs that stopped part-way. Installs download again when needed.",
    size: 31_500_000,
    recommended: true,
    permanent: false,
  },
  {
    id: "old-logs",
    title: "Previous logs",
    detail: "Older halves of logs that grew past their size limit.",
    size: 4_900_000,
    recommended: true,
    permanent: false,
  },
  {
    id: "logs",
    title: "Current logs",
    detail: "Empties every log, including the record of what AI tools did. Services keep running and write new lines as usual.",
    size: 1_300_000,
    recommended: false,
    permanent: false,
  },
  {
    id: "runtime-php-8.2",
    title: "PHP 8.2",
    detail: "Installed (8.2.29), but no site uses it and it isn't the default. A project pinned to it outside your sites would need it installed again.",
    size: 96_000_000,
    recommended: false,
    permanent: false,
  },
  {
    id: "data-mariadb",
    title: "MariaDB data",
    detail: "MariaDB is no longer installed, but its data was kept in case it comes back. Deleting it can't be undone.",
    size: 188_000_000,
    recommended: false,
    permanent: true,
  },
];


/** The starters the browser preview offers, as the app lists them. */
const PREVIEW_STARTERS: Starter[] = [
  { id: "wordpress", name: "WordPress", category: "site", description: "The latest WordPress, with its database made in MySQL or MariaDB" },
  { id: "woocommerce", name: "WordPress + WooCommerce", category: "site", description: "The latest WordPress with the WooCommerce shop plugin, switched on after WordPress's install page" },
  { id: "wordpress-sqlite", name: "WordPress on SQLite", category: "site", description: "A light WordPress for tests and demos: no database server, its data in one file. Not for sites that go live, as live hosts use MySQL" },
  { id: "laravel", name: "Laravel", category: "site", description: "A new Laravel app, made with Composer" },
  { id: "symfony", name: "Symfony", category: "site", description: "A new Symfony app (the skeleton), made with Composer" },
  { id: "drupal", name: "Drupal", category: "site", description: "The recommended Drupal project, made with Composer, with its database made in MySQL or MariaDB" },
  { id: "joomla", name: "Joomla", category: "site", description: "The latest Joomla, with its database made in MySQL or MariaDB; Joomla's installer asks the rest" },
  { id: "django", name: "Django", category: "site", description: "A new Django project in its own .venv; Stackyard runs its server" },
  { id: "astro", name: "Astro", category: "site", description: "A new Astro site; Stackyard runs its dev server" },
  { id: "react", name: "React", category: "site", description: "A React app with Vite and TypeScript; Stackyard runs its dev server" },
  { id: "vue", name: "Vue", category: "site", description: "A Vue app with Vite and TypeScript; Stackyard runs its dev server" },
  { id: "svelte", name: "Svelte", category: "site", description: "A Svelte app with Vite and TypeScript; Stackyard runs its dev server" },
  { id: "nextjs", name: "Next.js", category: "site", description: "A Next.js app with TypeScript; Stackyard runs its dev server" },
  { id: "nuxt", name: "Nuxt", category: "site", description: "A new Nuxt app; Stackyard runs its dev server" },
  { id: "static", name: "Static HTML", category: "site", description: "An index.html, a stylesheet and a script, served as they are" },
  { id: "node-server", name: "Node.js server", category: "app", description: "A small Node.js server with no packages; Stackyard runs it and restarts it on changes" },
  { id: "python-scripts", name: "Python scripts", category: "app", description: "A main.py to start from; run it in the terminal" },
];
