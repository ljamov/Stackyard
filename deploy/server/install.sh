#!/usr/bin/env bash
# Sets up a fresh Debian 12 or Ubuntu 24.04 server for Stackyard:
# Caddy (websites with automatic HTTPS), PHP-FPM, MariaDB, a firewall,
# and the Stackyard runner, which keeps the server connected to
# Stackyard Cloud for the phone page and AI apps.
#
#   curl -fsSL https://raw.githubusercontent.com/ljamov/Stackyard/master/deploy/server/install.sh | sudo bash -s -- --key SY-XXXX-...
#
# Run it again at any time: every step checks first and skips what's done.
set -euo pipefail

KEY=""
PHP_VERSION=""
VERSION="latest"
while [ $# -gt 0 ]; do
  case "$1" in
    --key) KEY="$2"; shift 2 ;;
    --php) PHP_VERSION="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(id -u)" -eq 0 ] || { echo "Run it as root (sudo)." >&2; exit 1; }
. /etc/os-release
case "$ID" in debian|ubuntu) ;; *) echo "This script knows Debian and Ubuntu; this is $PRETTY_NAME." >&2; exit 1 ;; esac
ARCH="$(uname -m)"
[ "$ARCH" = "x86_64" ] || { echo "Stackyard's server build is for x86_64; this server is $ARCH." >&2; exit 1; }

step() { printf '\n== %s\n' "$*"; }
export DEBIAN_FRONTEND=noninteractive

step "System packages"
apt-get update -q
apt-get install -y -q curl ca-certificates gnupg debian-keyring debian-archive-keyring apt-transport-https ufw unattended-upgrades

step "Caddy"
if ! command -v caddy >/dev/null; then
  curl -fsSL https://dl.cloudsmith.io/public/caddy/stable/gpg.key | gpg --dearmor --yes -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
  curl -fsSL https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt > /etc/apt/sources.list.d/caddy-stable.list
  apt-get update -q
  apt-get install -y -q caddy
fi
mkdir -p /etc/caddy/sites /var/log/caddy /var/www
chown caddy:caddy /var/log/caddy
if ! grep -q "import /etc/caddy/sites/\*.caddy" /etc/caddy/Caddyfile 2>/dev/null; then
  cat > /etc/caddy/Caddyfile <<'CADDY'
# Managed by Stackyard: each website is a file in /etc/caddy/sites,
# added with `stackyard server add <domain>`.
{
	servers {
		protocols h1 h2 h3
	}
}
import /etc/caddy/sites/*.caddy
CADDY
fi

step "PHP"
if [ -n "$PHP_VERSION" ] && [ "$ID" = "debian" ] && [ ! -f /etc/apt/sources.list.d/php.list ]; then
  # Other PHP versions than the system's come from packages.sury.org.
  curl -fsSL https://packages.sury.org/php/apt.gpg -o /usr/share/keyrings/sury-php.gpg
  echo "deb [signed-by=/usr/share/keyrings/sury-php.gpg] https://packages.sury.org/php/ $VERSION_CODENAME main" > /etc/apt/sources.list.d/php.list
  apt-get update -q
elif [ -n "$PHP_VERSION" ] && [ "$ID" = "ubuntu" ] && ! ls /etc/apt/sources.list.d/ | grep -q ondrej; then
  apt-get install -y -q software-properties-common
  add-apt-repository -y ppa:ondrej/php
  apt-get update -q
fi
P="php${PHP_VERSION}"
apt-get install -y -q "$P-fpm" "$P-mysql" "$P-curl" "$P-gd" "$P-intl" "$P-mbstring" "$P-xml" "$P-zip" "$P-bcmath" "$P-opcache" "$P-imagick" || \
  apt-get install -y -q "$P-fpm" "$P-mysql" "$P-curl" "$P-gd" "$P-intl" "$P-mbstring" "$P-xml" "$P-zip" "$P-bcmath" "$P-opcache"
# Caddy reads the PHP-FPM socket.
for pool in /etc/php/*/fpm/pool.d/www.conf; do
  sed -i 's/^listen.owner = .*/listen.owner = caddy/; s/^listen.group = .*/listen.group = caddy/' "$pool"
done
systemctl restart 'php*-fpm' || true

step "MariaDB"
apt-get install -y -q mariadb-server
systemctl enable --now mariadb

step "WP-CLI"
if ! command -v wp >/dev/null; then
  curl -fsSL https://raw.githubusercontent.com/wp-cli/builds/gh-pages/phar/wp-cli.phar -o /usr/local/bin/wp
  chmod +x /usr/local/bin/wp
fi

step "Firewall: SSH, HTTP and HTTPS only"
ufw allow OpenSSH >/dev/null
ufw allow 80/tcp >/dev/null
ufw allow 443 >/dev/null
ufw --force enable >/dev/null

step "Stackyard"
if [ "$VERSION" = "latest" ]; then
  URL="https://github.com/ljamov/Stackyard/releases/latest/download/stackyard-linux-x86_64"
else
  URL="https://github.com/ljamov/Stackyard/releases/download/v${VERSION#v}/stackyard-linux-x86_64"
fi
curl -fsSL "$URL" -o /usr/local/bin/stackyard.new
chmod +x /usr/local/bin/stackyard.new
mv /usr/local/bin/stackyard.new /usr/local/bin/stackyard
mkdir -p /var/lib/stackyard
if [ -n "$KEY" ]; then
  STACKYARD_HOME=/var/lib/stackyard stackyard licence add "$KEY"
fi
install -m 0644 /dev/stdin /etc/systemd/system/stackyard-runner.service <<'UNIT'
[Unit]
Description=Stackyard runner: keeps this server connected to Stackyard Cloud
After=network-online.target
Wants=network-online.target

[Service]
Environment=STACKYARD_HOME=/var/lib/stackyard
ExecStart=/usr/local/bin/stackyard runner
Restart=always
RestartSec=10

[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl enable caddy
systemctl reload-or-restart caddy
if STACKYARD_HOME=/var/lib/stackyard stackyard licence | grep -q '"active"'; then
  systemctl enable --now stackyard-runner
  systemctl restart stackyard-runner
  echo "The runner is on: turn on Remote access in Stackyard to pair a phone with this server."
else
  echo "Stackyard is installed. Add your Pro key to start the runner:"
  echo "  sudo bash install.sh --key SY-XXXX-..."
fi

step "Done"
echo "Add a website:   sudo stackyard server add example.com --php"
echo "See services:    stackyard server services"
echo "MariaDB is only reachable from this server. Make a database with: sudo mariadb"
