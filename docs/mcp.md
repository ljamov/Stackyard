# AI coding tools (MCP)

Let Claude Code, Cursor and other AI tools see and manage your local stack, with you deciding what they may do.

`stackyard mcp` is an [MCP](https://modelcontextprotocol.io) server, so Claude Code, Cursor,
Claude Desktop, Windsurf and other AI tools can see and manage your local stack. Switch on the
**MCP server** module in Settings (or `stackyard modules on mcp`), then add it to your AI tool;
the MCP server screen and `stackyard mcp setup` show the exact line, for example:

```sh
claude mcp add --scope user stackyard -- stackyard mcp
```

With the module off, AI tools get no tools at all and nothing runs.

## Connect in one click

The **MCP server** screen lists the AI apps Stackyard knows and adds itself to their settings with
**Add**, or to every one on this computer with **Add to every app found** (`stackyard mcp connect all`):

| App | Settings file |
| --- | --- |
| Claude Desktop | `%APPDATA%\Claude\claude_desktop_config.json` (the Microsoft Store copy's own folder when that is the one installed) |
| Claude Code | `~/.claude.json` |
| ChatGPT desktop app and Codex | `~/.codex/config.toml` (both read it) |
| Cursor | `~/.cursor/mcp.json` |
| Windsurf | `~/.codeium/windsurf/mcp_config.json` |
| VS Code (Copilot) | `%APPDATA%\Code\User\mcp.json` |
| Cline | VS Code's `globalStorage\saoudrizwan.claude-dev\settings\cline_mcp_settings.json` |
| Gemini CLI | `~/.gemini/settings.json` |
| GitHub Copilot CLI | `~/.copilot/mcp-config.json` |
| opencode | `~/.config/opencode/opencode.json` |
| Qwen Code | `~/.qwen/settings.json` |
| Kiro | `~/.kiro/settings/mcp.json` |
| LM Studio | `~/.lmstudio/mcp.json` |
| Antigravity | `~/.gemini/antigravity/mcp_config.json` |

Everything else in those files stays as it was, and each file is copied to
`<file>.stackyard-backup` before the first change. Restart the AI app to see Stackyard.

**ChatGPT on the web** can't start programs on your computer. It reaches them through OpenAI's
`tunnel-client`: make a tunnel on platform.openai.com (Settings › Tunnels), download
`tunnel-client` there, set `CONTROL_PLANE_API_KEY` to a runtime key, and run the two commands the
MCP server screen (or `stackyard mcp setup`) shows. Then add a custom MCP server in ChatGPT and
pick **Tunnel**.

## Everything the app can do

Every button in the Stackyard app is also an *app action* AI tools can run, so an agent never has
to ask you to click something:

| Tool | What it does |
| --- | --- |
| `find_app_actions` | Finds actions by words (`wordpress plugin`, `share site`, `git push`) with their arguments, or lists every action's name |
| `get_app_info` | Runs an action that only reads, e.g. `wp_overview` (always allowed) |
| `run_app_action` | Runs any action with its arguments, as if you clicked it (off until you allow it) |

Each action has a kind. **read** actions change nothing. **private** ones read your data (database
rows, visits through a share link, files on a server). **change** ones change something you can
change back. **risky** ones delete, overwrite or restore, and wait until you allow them on a card in
the app (unless you turned *Ask me first* off). **live** ones touch a live server or the internet
(push to a live site, git push, sharing a site, a public webhook address) and always wait for the
card. AI tools never get the actions that answer those cards, change their own permissions, use
your licence key or type into your terminals.

**Allow everything** on the MCP server screen allows every tool at once and keeps *Ask me first*
on. Actions run in the app: when it is closed, it starts in the tray without its window, and a
hidden window opens only while an agent works and closes a few minutes after.

The same actions work from a terminal, for agents that only have a shell:

```sh
stackyard app                                   # every action's name, by area
stackyard app find wordpress users              # matching actions with their arguments
stackyard app run wp_users '{"domain": "shop.stack"}'
```

## What AI tools may do

These are always allowed, because they only look:

| Tool | What it does |
| --- | --- |
| `list_sites` | Sites with their address, folder, PHP or Node.js version, framework and any problem |
| `list_services` | Services, whether they are installed and running, and their ports |
| `list_runtimes` | Installed PHP, Node.js, Python, Go and Java versions and the defaults |
| `list_databases` | MySQL, MariaDB or PostgreSQL databases with sizes, or one database's tables (names only, never the data) |
| `read_logs` | The last lines of a service's, a PHP version's or a scheduled task's log |
| `list_tasks` | Scheduled tasks with their schedule, next run and how the last run went (needs the *Task scheduler* module) |
| `list_backups` | Database backups and site backups, with size and date |
| `upload_ignore_list` | Files and folders never uploaded or pushed to a live site (AI tool folders, secrets…), for every site or one |
| `list_wordpress_environments` | WordPress sites with their stagings and the live site each was cloned from |
| `wordpress_overview` | A WordPress site's versions, database, theme, plugins and themes, debug settings (the live site's too, for a copy), snapshots and live backups |
| `read_wordpress_log` | The last lines of a WordPress site's `debug.log` |

These are off until you allow them, in **Settings › AI tools**, on the **MCP server** screen, or
with `stackyard mcp allow <tool>` (`stackyard mcp allow all` for every one, `deny` to turn off):

| Tool | What it does |
| --- | --- |
| `start_service`, `stop_service`, `restart_service` | Start, stop or restart an installed service |
| `create_site` | Add a site for a project folder |
| `set_site_runtime` | Switch the PHP, Node.js, Python, Go or Java version a site runs on |
| `install_runtime` | Download and install a runtime version, e.g. PHP 8.3 before switching a site to it |
| `backup_database` | Save a MySQL, MariaDB or PostgreSQL database to a new backup file |
| `backup_site` | Pack a site's files and database into a new backup zip (needs the *Site backups* module) |
| `add_upload_ignore` | Add files or folders to a site's ignore list so they never go to a server; it can only add |
| `query_database` | Run one `SELECT`, `SHOW`, `DESCRIBE` or `EXPLAIN` statement and return the rows |
| `change_database` | Run SQL that changes data or tables (`INSERT`, `UPDATE`, `DELETE`, `CREATE TABLE`...) |
| `create_wordpress_staging` | Make a staging of a WordPress site, from the main site, another staging or the live site |
| `set_wordpress_debug` | Switch `WP_DEBUG`, `WP_DEBUG_LOG`, `WP_DEBUG_DISPLAY`, `SCRIPT_DEBUG` and `SAVEQUERIES` in a local copy's `wp-config.php` |
| `run_wp_cli` | Run a WP-CLI command in a local WordPress site |
| `merge_wordpress_staging` | List a staging's changes, or merge them into the main site or another staging |
| `destroy_wordpress_staging` | Move a staging to the trash, where it stays 7 days |

The WordPress tools appear only while the *WordPress tools* module is on, and work for sites in
parked folders too. `set_wordpress_debug` changes only this computer's `wp-config.php`, which a push
never sends. Pushing to or pulling from a live site, uploading to your servers and restoring
backups are app actions of kind *live* or *risky*: an AI tool can ask for them with
`run_app_action`, and they happen only once you allow them on the card.

An AI tool that is already connected sees tools appear and disappear as you switch them, without
reconnecting.

## Databases

The database tools work with MySQL or MariaDB, whichever is installed and switched on (the running
one when both are). `list_databases` and `backup_database` also take `server: "postgres"` for
PostgreSQL; querying and changing stay with MySQL and MariaDB. `query_database` runs in a read-only transaction, so even a query that tries
to write is refused by the server. Results return 100 rows by default, up to 1000 with `max_rows`,
and long values are cut off.

`change_database` can change and delete rows and tables, so allow it only for databases holding
nothing you can't lose; make a backup on the Databases screen first. It never drops a whole
database. Both tools refuse SQL that reads or writes files on your computer (`INTO OUTFILE`,
`LOAD DATA INFILE`, `LOAD_FILE`) and the `mysql` client's own commands, such as `\!` or `system`.

## The activity log

Every call is recorded with the AI tool's name, what it asked for and whether it worked. See it on
the MCP server screen or with `stackyard mcp log`.

Deleting sites, whole databases or files is never offered.

---

[← Back to the README](../README.md)
