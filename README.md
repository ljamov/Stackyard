<div align="center">

<img src="public/logo.svg" alt="Stackyard logo" width="88" height="88">

# Stackyard

**Your whole local dev stack in one fast desktop app. No containers.**

PHP, Node.js, Python, Go, Java, Bun, Deno, .NET, MySQL, MariaDB, PostgreSQL, MongoDB and more,
running natively on Windows, with local HTTPS sites like `https://myapp.stack`, live server sync
with a side-by-side file browser, a full WordPress workflow (clone a live site, stage, merge, push
and pull) and a built-in MCP server for AI coding tools.

[![Latest release](https://img.shields.io/github/v/release/ljamov/Stackyard?color=F2B035&label=release)](https://github.com/ljamov/Stackyard/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/ljamov/Stackyard/ci.yml?branch=master&label=CI)](https://github.com/ljamov/Stackyard/actions/workflows/ci.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-1F242C)
![Built with Tauri 2 and Rust](https://img.shields.io/badge/built%20with-Tauri%202%20%2B%20Rust-F7CD72)

[**Download**](https://github.com/ljamov/Stackyard/releases/latest) ·
[Website](https://ljamov.github.io/Stackyard/) ·
[Features](#features) ·
[Live sync](#live-servers-without-surprises) ·
[WordPress](#wordpress-from-live-to-local-and-back) ·
[Quick start](#quick-start) ·
[CLI](docs/cli.md) ·
[MCP](docs/mcp.md) ·
[What's new](https://ljamov.github.io/Stackyard/changelog.html) ·
[Contributing](CONTRIBUTING.md)

<br>

<img src="docs/images/dashboard.png" alt="Home: services with memory use, Start all and Stop all, Fix problems and your projects" width="900">

</div>

## Why Stackyard

- **Native, not virtual.** Services run straight on Windows. No Docker, no VM, no waiting for
  containers to boot.
- **Light on memory.** MySQL, MariaDB and PHP go to sleep after 20 minutes unused and wake up on
  the next visit by themselves. Every runtime, service and screen is a module: off means nothing is
  downloaded, nothing runs and the screen is gone.
- **Per-project versions.** One project on PHP 8.2, the next on 8.5, a third on Node 22. The
  browser and the terminal always agree on which version a project uses, and a `stackyard.toml`
  in the folder gives a teammate the same setup.
- **Real HTTPS on real-looking domains.** Every project gets `https://<name>.stack` with a trusted
  certificate, plus extra names like `api.shop.stack` and a QR code to open it on your phone.
- **Live servers without surprises.** Compare your folder with the server side by side, see what
  changed inside a file, tick what goes, and undo an upload. AI tool folders, `.git`,
  `node_modules` and `.env` stay home by default.
- **WordPress, both ways.** Copy a live WordPress or WooCommerce site to your computer, try
  changes on a staging copy, merge them, and push them back, with backups at every step.
- **AI-ready.** One click connects Claude Desktop, Claude Code, Cursor, Windsurf or VS Code to
  Stackyard's MCP server. Risky actions wait for you to allow them in the app.

## Features

<table>
<tr>
<td width="50%" valign="top">

### 📁 Projects and sites
- **One list of everything you build**, split into **Apps** and **Sites** in the side bar
- **14 site starters**: WordPress, WooCommerce, Laravel, Symfony, Drupal, Joomla, Astro, Next.js, Nuxt, React, Vue, Svelte, Django or static HTML, database and config included
- **App starters**: a WordPress plugin or theme, a PHP package, a Node.js server or Python scripts
- **Park a folder** and every project inside shows up; your own order and **groups**, with pictures of each home page
- **Start and Stop per site**, also from the tray, which has a menu per site
- **Preview tab** that reloads when you save, with phone and tablet widths
- **Checks tab**: broken links, slow or heavy pages, missing titles, descriptions and alt text; **Export as plain HTML**
- **Duplicate**, **Save as blueprint** (reuse as a starter), **Change address**, **Reset WordPress**
- **Background workers** per site (queue workers, Horizon, schedulers, `npm run worker`) with logs and restart on crash

</td>
<td width="50%" valign="top">

### 🌐 Local domains and HTTPS
- Local domains ending in `.stack` (or `.test`, or any ending you like)
- Trusted HTTPS for every site, powered by Caddy, set up once
- **Extra names** such as `api.shop.stack`, and **Open on my phone** with a QR code
- **`.htaccess` rules followed**: redirects, rewrites, headers and denies become Caddy lines
- Node dev servers proxied automatically; **Django, FastAPI, Flask, Go, Spring Boot, Quarkus and Micronaut** apps run and served over HTTPS
- **Per-site settings**: folder served, HTTPS, environment, own PHP settings, start command, or keep them in **`stackyard.toml`** next to the code
- **Share links** with a password and an end time by default, `.env` and `.git` never served, over Cloudflare or Windows' own SSH

</td>
</tr>
<tr>
<td valign="top">

### 🔁 Live servers and sync
- **SFTP, FTPS or FTP** per site with Check connection, and Git: pull, commit, push, branches and a commit graph
- **Side-by-side browser**: your folder on the left, the server on the right, each file marked Same, Newer here, Only on server; drag and drop, right-click, a queue with Stop and Retry
- **Tick-box file tree** for every upload, download, push and pull; unticked files stay unticked next time
- **See what changed inside a file** before sending it
- **Ignore list** for all sites or per site, filled from `.gitignore` if you like
- **Undo an upload** (last 10 per server), **big uploads resume**, **push on save**
- **Secrets warning** before a `.env`, key or SQL dump leaves your computer

</td>
<td valign="top">

### 🟦 WordPress and WooCommerce
- **Clone from a live server** over SSH, SFTP or FTP, or from a hosting panel backup; several at once, with Pause and Resume
- **Import backup**: drop a cPanel, Plesk or DirectAdmin backup or a zip with its `.sql`, and get a working local site
- **Staging** copies, **merge** them back at three levels, and move single posts and pages between copies
- **Push to live and pull from live**, with live backups, maintenance mode and an automatic roll-back if a step fails
- Plugins, themes, users, debug log, search and replace, change table prefix, **check and repair the database**
- WooCommerce tools: scheduled actions, test-mode payments, test orders and customers
- **Theme and plugin projects** with Set version and Build .zip, no WordPress needed

</td>
</tr>
<tr>
<td valign="top">

### ⚙️ Runtimes
- **PHP 7.4 to 8.5** and **Node.js 20 to 26**, side by side
- **Python, Go, Java, Bun, Deno and .NET**, each a module you switch on
- **PHP settings screen** per version: limits, OPcache, extensions and Xdebug, no `php.ini` editing
- Pin a version per project with `stackyard.toml`, `.stackyard`, `.nvmrc`, `.php-version` or `.tool-versions`
- `php`, `composer`, `node`, `npm`, `python`, `go`, `java`, `bun`, `deno`, `dotnet` and `mysql` pick the right version in any terminal
- **Get Git** for Windows in one click when it's missing
- Every download checked against a published SHA-256

</td>
<td valign="top">

### 🗄️ Databases and services
- **MySQL 8.4**, **MariaDB 11.8**, **PostgreSQL 18**, **MongoDB 9.0**, and Redis 8 when you build for macOS or Linux
- **Meilisearch**, **Mailpit**, **SeaweedFS** (S3 storage), **NATS** (queue), and **your own services** from simple files
- **Databases screen**: tables, a query box that only reads until you tick Allow changes, backups and restore
- New databases get **their own user and password**, with `.env` / `wp-config.php` lines ready to paste
- **CSV export and import**, safer `.sql` imports, **nightly backups** (keeps 14), **phpMyAdmin** already logged in
- **Memory and CPU** shown on each running service; everything listens on `127.0.0.1` only

</td>
</tr>
<tr>
<td valign="top">

### 🤖 AI coding tools
- **Install Claude Code, Codex, Gemini CLI, GitHub Copilot CLI, Qwen Code and OpenCode** in one click, on Stackyard's own Node.js, and keep them updated
- **One-click MCP setup** for Claude Desktop, Claude Code, Cursor, Windsurf and VS Code
- AI tools see sites, services, databases, logs, site health and project files (passwords hidden), and can run tests
- **Approval cards**: database changes, staging merges, WP-CLI and tests wait for you to allow them in the app
- **Notes for AI** beside the preview, and **Write AGENTS.md** with the site's local setup
- Pushing to a live site, deleting sites, whole databases or files are never offered; every call is logged

</td>
<td valign="top">

### 🧰 Built-in tools
- **Webhooks**: catch, read, pass on and replay webhooks, with a public address for Stripe or GitHub
- **Image optimizer** (WebP, AVIF, smaller JPG/PNG) and **video optimizer** (MP4, WebM, GIF)
- **Live logs** with similar lines folded, and a **terminal** with tabs, several shells, clickable links and search, in the panel, a tab or its own window
- **Task scheduler** with crontab syntax
- **Open in your editor**: VS Code, Cursor, Windsurf, PhpStorm, Zed and more
- **Fix problems** on Home (and `stackyard doctor`) with fix buttons, and a **debug bundle** with passwords blanked out

</td>
</tr>
<tr>
<td valign="top">

### ⚡ Speed and memory
- **Sleep when idle**: MySQL, MariaDB and PHP stop after 20 minutes unused and wake on the next visit
- **Start all / Stop all** from Home or Services
- **Start with Windows** in the tray, optionally with your services
- Fast start, even after a crash, and no background work while the window is minimized
- Switch off any module you don't use: it downloads and runs nothing

</td>
<td valign="top">

### 🖥️ Workspace, moving in and updates
- Tabs that keep working in the background, a bottom panel with Problems, Logs and Terminal
- Command palette (**Ctrl+Shift+P**), quick open (**Ctrl+P**) and keys you can change
- Dark, light, high contrast or **your own VS Code theme**, any accent color; seven languages, add your own with one file
- **Move in from XAMPP, Laragon, Local and WordPress Studio**, and **move to another computer** with one workspace file
- Signed auto-updates with release notes, **beta versions** and **Roll back**
- A full `stackyard` CLI that drives the same engine

</td>
</tr>
</table>

### ⭐ Stackyard Pro: coming soon

**Stackyard Connect**, a WordPress plugin for your live sites, will be a Pro feature. Install it on a
live site and Stackyard can clone, pull and push that site with a connection code, with no FTP or
SSH login, and export the whole site as one file on any host. Everything else above stays free and
open source.

## Quick start

1. **Download** the Windows installer from the
   [latest release](https://github.com/ljamov/Stackyard/releases/latest):
   `Stackyard_<version>_x64-setup.exe` (no admin needed) or the `.msi`, for Windows 10 and 11 (x64).

   > The installer is not code-signed yet, so the first start needs one extra click: choose
   > **More info**, then **Run anyway**.

   Installers are built for Windows only for now. The code still runs on macOS and Linux, so you
   can [build it from source](#build-from-source) there.

2. **Open Stackyard.** The first-run screen asks where to keep Stackyard's files and your sites
   (`C:\stackyard` and `C:\stackyard\www` by default) and what to install. Then click **Set up**
   for local domains. It asks for permission once to make `.stack` names and HTTPS work. Until
   then, every site also works at `<name>.localhost`.
3. **Click New project**, pick App or Site and what it starts from (WordPress, Laravel, Symfony,
   Next.js, Nuxt, Django and more), or park your code folder so every project in it shows up.
   Have a live WordPress site? Use **Clone a live WordPress** or **Import backup**. Coming from
   XAMPP, Laragon, Local or WordPress Studio? **Import backup › Move in from another tool** finds
   your sites and brings them over.
4. **Click Start all** on Home, then open `https://<name>.stack`. Anything not working? **Fix
   problems** on Home checks the whole setup and offers a fix button.

Prefer the terminal? The same steps as commands:

```sh
stackyard system setup                 # local domains and HTTPS
stackyard sites park ~/Code            # every folder in ~/Code becomes a site
stackyard runtimes install php 8.4
stackyard sites new blog wordpress     # a ready WordPress site at https://blog.stack
stackyard wp clone                     # copy a live WordPress site (see --help)
stackyard start                        # run every installed service in the background
stackyard use php 8.3                  # pin a version for the current project
stackyard doctor                       # check the setup and say what to fix
```

## A quick look

<table>
<tr>
<td width="50%"><img src="docs/images/sites.png" alt="Sites screen: three local HTTPS sites running Laravel, Vite and WordPress, with pictures and icon buttons"></td>
<td width="50%"><img src="docs/images/projects.png" alt="Projects screen with the New project form: App or Site, and starters for WordPress, WooCommerce, Laravel, Astro, Next.js, Nuxt, Symfony, Drupal, Joomla, Django and more"></td>
</tr>
<tr>
<td><img src="docs/images/sync.png" alt="Side-by-side browser: the site folder on the left, the server on the right, each file marked Same, Different size, Only on server or Ignored"></td>
<td><img src="docs/images/servers.png" alt="A site's Servers & Git tab with its ignore list: .git, node_modules, .claude, .cursor, CLAUDE.md, AGENTS.md and more"></td>
</tr>
<tr>
<td><img src="docs/images/preview.png" alt="A site's Preview tab at tablet width, with Reload when a file is saved and Notes for AI beside it"></td>
<td><img src="docs/images/checks.png" alt="A site's Checks tab: one broken link and pages with a missing description, missing title, images without alt text and a slow answer"></td>
</tr>
<tr>
<td><img src="docs/images/wordpress.png" alt="A WordPress copy of a live site: Pull from live and Push to live, and its Staging tab with a staging and a form for a new one"></td>
<td><img src="docs/images/import.png" alt="Import backup screen: drop a hosting panel backup or a zip with its .sql to make a local site"></td>
</tr>
<tr>
<td><img src="docs/images/move-in.png" alt="Move in from another tool: sites found in XAMPP and WordPress Studio, ticked to move into Stackyard"></td>
<td><img src="docs/images/services.png" alt="Services screen: Caddy, MySQL, PostgreSQL, Mailpit and MongoDB with memory use, and turned-off services below"></td>
</tr>
<tr>
<td><img src="docs/images/runtimes.png" alt="Runtimes screen with PHP 7.4 to 8.5, three versions installed"></td>
<td><img src="docs/images/php-settings.png" alt="PHP settings for one version: memory and upload limits, OPcache, Xdebug and extensions"></td>
</tr>
<tr>
<td><img src="docs/images/databases.png" alt="Databases screen listing a database's tables, with Query and Backups tabs and CSV export"></td>
<td><img src="docs/images/webhooks.png" alt="Webhooks screen: the catcher running, passing requests on to shop.stack, with a caught Stripe webhook opened"></td>
</tr>
<tr>
<td><img src="docs/images/mcp.png" alt="MCP server screen: one-click setup for Claude Desktop, Claude Code, Cursor, Windsurf and VS Code, and Ask me first for risky actions"></td>
<td><img src="docs/images/ai-tools.png" alt="AI tools screen: Claude Code and Codex installed, Gemini CLI and others ready to install, each opening in a chosen site's folder"></td>
</tr>
<tr>
<td><img src="docs/images/terminal.png" alt="The Terminal in the bottom panel with two tabs, opened in a site's folder, running stackyard status, php -v and node -v"></td>
<td><img src="docs/images/logs.png" alt="The Logs panel with search, per-service logs, folded similar lines and a Debug bundle button"></td>
</tr>
<tr>
<td><img src="docs/images/images.png" alt="Image optimizer making WebP and AVIF copies of images"></td>
<td><img src="docs/images/videos.png" alt="Video optimizer making MP4, WebM and GIF copies of videos"></td>
</tr>
<tr>
<td><img src="docs/images/settings.png" alt="Settings screen with updates, beta versions and Roll back, theme, accent color, icons and density"></td>
<td><img src="docs/images/light.png" alt="Home in the light theme"></td>
</tr>
</table>

## Live servers without surprises

- **Browse and compare.** Open a server on a site's Servers & Git tab and your folder and the
  server sit side by side. Each file is marked Same, Newer here, Only on server or Ignored. Drag
  files across or right-click them; transfers go into a queue with progress, Stop and Retry.
- **Pick what goes.** Upload, download, live push and pull show the changes as a tree with tick
  boxes, a filter and New/Changed/Delete switches. What you untick stays unticked next time.
- **Look before you send.** Open any changed file to see the lines that differ.
- **Leave the right things at home.** The ignore list keeps `.git`, `node_modules`, caches, AI
  tool folders (`.claude`, `.cursor`, `CLAUDE.md`, `AGENTS.md`…), editor folders, `.env` and keys
  out of every transfer. Change it for all sites in Settings or per site, or add lines from the
  site's `.gitignore`. Sending a `.env`, key or SQL dump anyway asks first.
- **Undo and resume.** The server's copies are kept before an upload or delete (last 10 per
  server), so Undo puts the server back. Big uploads pick up where they stopped.
- **Push on save.** Switch it on for a server and files go up a few seconds after you save them.
  It never deletes on the server and holds back files that look like secrets.

See [docs/remote.md](docs/remote.md).

## WordPress: from live to local and back

- **Clone from a live server.** Give Stackyard the SSH, SFTP or FTP login (or a hosting panel
  backup) and it makes a working local copy: the database password comes from the live
  `wp-config.php`, every address is changed to the local one, mail goes to Mailpit, payments go
  into test mode and outside calls are capped so a slow API can't hold up a page. You see the size
  of each part first, can leave media on the live site, run several clones at once, and pause or
  resume them, also after a restart.
- **Import backup.** Drop a backup on the Import backup screen: a cPanel, Plesk or DirectAdmin
  backup, a zip with its `.sql`, or a site file from Stackyard. It unpacks once with a progress bar,
  on the drive your sites live on, and can replace a site you already have (after backing it up).
- **Staging and merge.** Make a full staging copy next to the site, then merge it back as code only,
  code and picked settings, or everything, with conflicts shown for you to decide. Single posts and
  pages move between copies with their images. Snapshots let you undo.
- **Push and pull.** The Live site tab shows what changed on each side. A push backs up the live
  database and every file it changes, shows the maintenance page, checks the site afterwards and
  puts the backup back by itself if a step fails. A site made locally can be put on a host the
  same way. Each side keeps its own `wp-config.php`.
- **Day-to-day tools.** Plugins and themes as in wp-admin, log in as any user, debug switches with a
  live `debug.log`, search and replace that keeps serialized data intact, change the table prefix,
  check and repair the database, and WooCommerce tools.
- **Themes and plugins as projects.** Work on a theme or plugin in its own folder, set its version
  and build the `.zip` you upload, into the project's `dist\` folder.
- **From the terminal or an AI tool.** `stackyard wp` clones, stages, merges, pushes and pulls; the
  MCP server can look at WordPress sites and, once you allow it, make stagings and run WP-CLI.

See [docs/wordpress.md](docs/wordpress.md).

## What you get out of the box

| Service | Port | Platforms | Default |
| --- | --- | --- | --- |
| Caddy 2 (web server, HTTPS) | 80, 443 (8080, 8443 when taken) | All | On |
| MySQL 8.4 | 3306 | All | On |
| MariaDB 11.8 | 3306 | Windows, Linux | Off |
| PostgreSQL 18 | 5432 | All | Off |
| Redis 8 | 6379 | macOS, Linux (no Windows build exists) | Off |
| Meilisearch 1 | 7700 | All | Off |
| Mailpit | 1025 (SMTP), 8025 (web) | All | Off |
| MongoDB 9.0 | 27017 | All | Off |
| SeaweedFS 4 (S3 storage) | 8333 (S3), 23646 (web) | All | Off |
| NATS 2 (queue) | 4222, 8222 (web) | All | Off |

When a port is taken by another app, the service uses the next free port and keeps it.
MySQL and MariaDB start with user `root` and PostgreSQL with user `postgres`, all without a
password. Switch modules on in **Settings** or with `stackyard modules on <id>`.

## Pin versions per project

Drop a `.stackyard` file in a project (or run `stackyard use php 8.3`):

```toml
php = "8.3"
node = "22"
```

Or save the whole site setup as `stackyard.toml` from the site's Settings tab, commit it, and a
second computer or a teammate gets the same versions, served folder, variables, workers and
services when they add the folder:

```toml
root = "public"
services = ["mysql"]

[versions]
php = "8.4"

[env]
APP_ENV = "local"

[[workers]]
name = "Queue"
command = "php artisan queue:work"
auto_start = true
```

Variables that look like passwords are left out when it is saved. The site in your browser and the `php`/`node` commands in your terminal both follow it. An existing
`.nvmrc`, `.node-version`, `.php-version` or `.tool-versions` works too. Without one, Stackyard uses
the site's version, then your default, then the newest installed. Each site's own tab has a PHP and a
Node.js picker, and installs a missing version for you.
`stackyard which` shows what each command will run, and why.

## AI coding tools

The **AI tools** screen installs Claude Code, Codex CLI, Gemini CLI, GitHub Copilot CLI, Qwen Code
and OpenCode with npm on Stackyard's own Node.js, shows when an update is out, and opens a tool in a
new terminal window in the site folder you pick. With the terminal commands on, `claude`, `codex`
and the others also work in any terminal. See [docs/ai-tools.md](docs/ai-tools.md).

## Connect your AI coding tool

Switch on the **MCP server** module in Settings, open the **MCP server** screen and click **Add**
next to Claude Desktop, Claude Code, Cursor, Windsurf or VS Code. Stackyard adds itself to that
tool's MCP settings and keeps everything else in the file. By hand, it is:

```sh
claude mcp add --scope user stackyard -- stackyard mcp
```

AI tools can always list sites, services, runtimes and databases, read logs, check a site's health
and read project files (passwords hidden). Starting and stopping services, creating sites, changing
runtimes, querying or changing databases and running tests stay off until you allow them. With
**Ask me first** on, database changes, staging merges, WP-CLI and tests show an approval card in
the app and wait for you. **Write AGENTS.md** on a site's Preview tab tells AI tools the site's
local address, versions and database.
See [docs/mcp.md](docs/mcp.md).

## Documentation

| Guide | What's in it |
| --- | --- |
| [Sites, local domains and HTTPS](docs/sites.md) | Framework detection, parked folders, domain endings, what setup changes on each OS |
| [Runtimes and the terminal](docs/runtimes.md) | Where versions come from, PATH shims, Stackyard Shell, Composer |
| [Services](docs/services.md) | Every service in detail, the Databases and Logs screens, disk cleanup, background mode |
| [WordPress and WooCommerce](docs/wordpress.md) | Plugins, themes, users, debug log, search and replace, WooCommerce tools |
| [Site settings, backups and public links](docs/site-tools.md) | Per-site settings, backup and restore, moving a site to another computer, sharing it |
| [Scheduled tasks](docs/scheduler.md) | Schedules, how tasks run, where output goes |
| [Servers and Git](docs/remote.md) | SFTP, FTPS and FTP connections, uploads and downloads, passwords, Git |
| [AI coding tools](docs/ai-tools.md) | Installing and updating Claude Code, Codex, Gemini CLI and others, opening them in a site |
| [MCP server](docs/mcp.md) | What AI tools can see and do, permissions, the call log |
| [Command line](docs/cli.md) | Every `stackyard` command, grouped by task |
| [Look and language](docs/appearance-and-languages.md) | Themes, accent colors, languages, adding your own translation |
| [Updates and releases](docs/updates.md) | How updates are signed and how to publish one |

## Build from source

You need Rust (stable) and Node.js 22. On Linux, also the WebKitGTK libraries
(see [CONTRIBUTING.md](CONTRIBUTING.md)).

```sh
git clone https://github.com/ljamov/Stackyard.git
cd Stackyard
npm install
npm run tauri dev          # the desktop app, with hot reload
npm run dev                # just the interface, in a browser, with sample data
cargo test --workspace     # Rust tests
```

The code is a Rust workspace: `crates/stackyard-core` holds the logic shared by the app, the CLI
and the MCP server, `crates/stackyard-cli` is the `stackyard` command, `src-tauri` is the Tauri 2
shell and `src` is the React + TypeScript interface. Settings and sites live as TOML in your OS
data folder; set `STACKYARD_HOME` to use another one.

## Roadmap

- [x] PHP and Node.js, per project
- [x] Caddy with local HTTPS, parked folders, framework detection
- [x] MySQL, MariaDB, PostgreSQL, Redis, Meilisearch, Mailpit
- [x] MongoDB, S3-compatible storage (SeaweedFS), NATS queue, PostgreSQL on the Databases screen
- [x] Databases screen, logs, task scheduler, disk cleanup
- [x] MCP server for AI coding tools
- [x] Signed auto-updates
- [x] Servers (SFTP, FTPS, FTP) and Git for each site
- [x] Starters for WordPress, Laravel and Astro
- [x] phpMyAdmin and an image optimizer
- [x] Update notifications with release notes
- [x] Python, Go and Java runtimes
- [x] Per-site settings, site backups, import and export, public links
- [x] Light and dark themes, accent colors, translations, changelog on the website
- [x] A workspace layout with tabs, command palette, shortcuts and VS Code themes
- [x] WordPress tools, clone from live, staging, merge, push and pull
- [x] Projects, apps and sites, with starters and theme/plugin builds
- [x] Import backup from hosting panels and zips
- [x] Live sync: side-by-side browser, tick-box tree, diff, ignore list, undo, resume, push on save
- [x] Sleep when idle, start with Windows, faster start
- [x] Site preview, checks, HTML export, blueprints, workers, `stackyard.toml`, phone QR codes
- [x] Bun, Deno and .NET, PHP settings screen, your own services, webhooks
- [x] One-click MCP setup, approval cards, AGENTS.md
- [x] Move in from XAMPP, Laragon, Local and WordPress Studio; move to another computer
- [ ] Stackyard Pro with the Stackyard Connect WordPress plugin (coming soon)
- [ ] macOS and Linux installers again
- [ ] Code-signed installers
- [ ] Pull request and CI status in the Git panel

## Contributing

Bug reports, ideas and pull requests are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md) for
the layout, the checks CI runs and the few ground rules.

## License

Copyright (c) 2026 Kristijan Ljamov. Stackyard is free software, licensed under the
[GNU Affero General Public License v3.0](LICENSE) (AGPL-3.0). You may use, change and share it; if
you share a changed version, or let people use one over a network, you must make its source code
available under the same licence.

It bundles the JetBrains Mono font under the SIL Open Font License 1.1, and the
[Codicons](https://github.com/microsoft/vscode-codicons) icon font by Microsoft under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) (used when you pick the Codicons icon set). Runtimes and services that Stackyard downloads keep their own licenses.
