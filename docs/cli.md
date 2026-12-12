# Command line

Everything the app does is also available as the `stackyard` command. It ships next to the app;
**Add to PATH** on the Runtimes screen (or `stackyard shims on`) puts it on your PATH. Every command
talks to whichever Stackyard is running services (the app, `stackyard start` or `stackyard up`), so a
change made in a terminal shows up in the app right away.

## Sites

```sh
stackyard sites add myapp --path ~/Code/myapp   # PHP, Node or static, detected
stackyard sites add legacy --php 7.4 --path ~/Code/legacy
stackyard sites add shop --node 22 --port 5173
stackyard sites add api --python 3.13 --path ~/Code/api   # also --go 1.26, --java 21
stackyard sites park ~/Code           # every project folder in ~/Code becomes a site
stackyard sites list
stackyard sites remove shop
stackyard sites backup blog           # files, database and settings in one zip (also backups, restore)
stackyard sites export blog ~/blog.zip   # one file for another computer
stackyard sites import ~/blog.zip     # add it there (--name, --path)
stackyard sites live-paths shop       # settings a copied site brought from its live server; --fix, --undo
stackyard system setup                # local domains and HTTPS, asks for your password once
stackyard tld                         # show the domain ending
stackyard tld .test                   # change it
```

## Services

```sh
stackyard start caddy                 # run the web server in the background (`stackyard start` = everything)
stackyard status                      # what is running, and where
stackyard stop                        # stop everything (`stackyard stop mysql` for one)
stackyard up                          # run the web server (and e.g. `stackyard up mysql`) until Ctrl+C
stackyard services                    # services, with installed and switched-off marked
stackyard services install caddy
stackyard services uninstall mailpit  # keeps its data
stackyard logs                        # every log there is
stackyard logs caddy -n 100 -f        # the end of a service's log, then new lines as they come
```

## Runtimes and the terminal

```sh
stackyard runtimes                    # versions, with installed and default marked
stackyard runtimes install php 8.4
stackyard runtimes default php 8.4
stackyard runtimes uninstall node 20
stackyard shims on                    # php, node, composer… with each project's versions, in every terminal
stackyard shell                       # or just in this terminal
stackyard use php 8.3                 # pin a version for this project
stackyard which                       # which version each command runs here, and why
```

## Databases

```sh
stackyard db                          # databases on the running MySQL or MariaDB
stackyard db create shop
stackyard db query shop "SELECT * FROM orders LIMIT 5"
stackyard db backup shop              # backups/shop/shop-<date>-<time>.sql.gz
stackyard db restore shop             # the newest backup (or name a file; --into another database)
stackyard db drop shop --yes
stackyard db --postgres               # the same for PostgreSQL (`stackyard start postgres`)
stackyard db --postgres backup shop   # backups/shop/shop-<date>-<time>.pg.sql.gz
psql -c "create database shop"        # PostgreSQL's own tools work too
pg_dump shop > shop.sql
redis-cli ping                        # Redis (`stackyard start redis`)
```

## WordPress

```sh
stackyard wp plugin list                          # any WP-CLI command, in this folder's site
stackyard wp option get home --site=shop.stack    # or in another site
stackyard wp clone shop --host example.com --user me   # clone a live site (password asked, or STACKYARD_LIVE_PASSWORD)
stackyard wp clone shop --files backup.tar.gz     # or from a hosting panel backup
stackyard wp staging new checkout --site shop.stack   # checkout.shop.stack; --from live, --no-media
stackyard wp staging list shop.stack
stackyard wp staging merge checkout.shop.stack    # what changed; add --level settings and --yes to merge
stackyard wp staging merge checkout.shop.stack --posts 12,40 --yes   # just these posts and pages
stackyard wp staging destroy checkout.shop.stack --yes   # to the trash for 7 days
stackyard wp push shop.stack                      # what changed since the last sync; --yes pushes it
stackyard wp pull shop.stack --level settings --yes
stackyard wp push shop.stack --level everything --confirm shop --yes
stackyard wp snapshots shop.stack                 # --undo <id> puts the site back
stackyard wp unlink shop.stack                    # unlink a copy from its live site; --yes does it
stackyard wp update-plugin shop.stack             # update Stackyard Connect on the live site
stackyard wp install shop.stack --server "New host" --url https://example.com --confirm example.com --yes
```

`wp push`, `wp pull` and the other commands that need a database start MySQL or MariaDB,
whichever is installed with its module on; a database asleep until first used counts as running.

## Scheduled tasks

```sh
stackyard tasks add "Laravel scheduler" --run "php artisan schedule:run" --every "* * * * *"
stackyard tasks                       # tasks, with their next and last runs
stackyard tasks run "Laravel scheduler"   # run one now, here in the terminal
stackyard tasks off "Laravel scheduler"   # `on` switches it back on; `remove` deletes it
stackyard tasks check "0 9 * * mon-fri"   # when a schedule would run
```

## AI coding tools

```sh
stackyard ai                          # Claude Code, Codex, Gemini CLI and more: versions, updates
stackyard ai install claude           # install with npm on Stackyard's Node.js (`update` for a newer one)
stackyard ai open claude shop.stack   # a new terminal window in a site's folder, running the tool
stackyard ai remove claude
```

## MCP server

```sh
stackyard mcp setup                   # how to add Stackyard to Claude Code, Cursor and others
stackyard mcp connect all             # add it to every AI app on this computer (or one: connect codex)
stackyard mcp tools                   # what AI tools may do
stackyard mcp allow start_service     # or `allow all`; `deny` turns it off again
stackyard mcp log                     # what AI tools did
stackyard app find wordpress users    # anything the app can do: find an action...
stackyard app run wp_users '{"domain": "shop.stack"}'   # ...and run it (risky ones ask in the app)
```

## Disk space and modules

```sh
stackyard cleanup                     # what takes space, and what can go
stackyard cleanup --recommended       # remove what is safe to remove
stackyard cleanup runtime-php-8.2     # or name items; service data also needs --yes
stackyard modules                     # every module, and whether it is on
stackyard modules on scheduler        # switch one on (`off` switches it off)
```

---

[← Back to the README](../README.md)
