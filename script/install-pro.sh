#!/bin/sh
# EasyTier Pro Linux node installer. Existing services/configurations are retained.
set -eu
umask 077

REPO=yinpengfei/easytier-pro
VERSION=latest
WEB_URL=
NODE_NAME=$(hostname)
SERVICE=
BIN_DIR=
PACKAGE_DIR=
STATE_DIR=/var/lib/easytier-pro-installer
CHECK=0
HEALTH_TIMEOUT=60
WORK=
LOCK=
BACKUP=
TRANSACTION=0
NEW_SERVICE=0
WAS_RUNNING=0
INIT=

say() { printf '%s\n' "$*"; }
die() { say "ERROR: $*" >&2; exit 1; }
usage() {
    cat <<'EOF'
Usage: sh install-pro.sh [options]
  --web-url URL        Control server URL, required only for a NEW node
  --hostname NAME      Name of a NEW node (defaults to system hostname)
  --version TAG        Release tag, or latest (default)
  --repo OWNER/REPO    Release repository (default: yinpengfei/easytier-pro)
  --service NAME      Existing service name; otherwise detect automatically
  --bin-dir PATH      Binary directory; otherwise detect from existing service
  --package-dir PATH  Offline package directory (archive plus .sha256)
  --state-dir PATH    Private backup/lock directory
  --health-timeout N  Seconds to wait for service and previous TUN addresses (60)
  --check             Inspect only; do not download or modify the installation

Supports Linux x86_64/aarch64, systemd, OpenRC and OpenWrt procd.
Existing service arguments, configurations and Web databases are NOT rewritten.
An existing stopped service stays stopped. New nodes register with the control
server; assign/apply a network template in the console to join the network.
EOF
}
while [ "$#" -gt 0 ]; do
    case "$1" in
        --help|-h) usage; exit 0 ;;
        --check) CHECK=1; shift; continue ;;
        --web-url|--hostname|--version|--repo|--service|--bin-dir|--package-dir|--state-dir|--health-timeout)
            [ "$#" -ge 2 ] && [ -n "$2" ] || die "Missing value for $1"
            case "$1" in
                --web-url) WEB_URL=$2 ;; --hostname) NODE_NAME=$2 ;;
                --version) VERSION=$2 ;; --repo) REPO=$2 ;;
                --service) SERVICE=$2 ;; --bin-dir) BIN_DIR=$2 ;;
                --package-dir) PACKAGE_DIR=$2 ;; --state-dir) STATE_DIR=$2 ;;
                --health-timeout) HEALTH_TIMEOUT=$2 ;;
            esac
            shift 2 ;;
        *) die "Unknown option: $1" ;;
    esac
done
[ "$(id -u)" -eq 0 ] || die "Run as root, or use sudo."
[ "$(uname -s)" = Linux ] || die "This installer manages Linux nodes only."
case "$(uname -m)" in x86_64|amd64) ARCH=x86_64 ;; aarch64|arm64) ARCH=aarch64 ;; *) die "No Pro package for this architecture yet." ;; esac
case "$VERSION" in ''|*[!A-Za-z0-9._-]*) die "Invalid release tag." ;; esac
case "$REPO" in *[!A-Za-z0-9._/-]*|/*|*/|*/*/*) die "Invalid repository." ;; esac
case "$REPO" in */*) : ;; *) die "Use OWNER/REPO." ;; esac
case "$NODE_NAME" in ''|*[!A-Za-z0-9._-]*) die "Use a hostname containing letters, numbers, dot, dash or underscore." ;; esac
case "$SERVICE" in *[!A-Za-z0-9_.@-]*) die "Invalid service name." ;; esac
case "$HEALTH_TIMEOUT" in ''|*[!0-9]*) die "Invalid health timeout." ;; esac
[ "$HEALTH_TIMEOUT" -ge 3 ] && [ "$HEALTH_TIMEOUT" -le 600 ] || die "Health timeout must be 3..600 seconds."
if [ -n "$WEB_URL" ]; then
    case "$WEB_URL" in wss://?*|ws://?*|tcp://?*|udp://?*|quic://?*) : ;; *) die "Unsupported control server URL." ;; esac
    # The value is stored in a root-only script for new nodes. Require URL-encoded values.
    case "$WEB_URL" in *[!A-Za-z0-9:/?\&=._~%+@#,-]*) die "URL contains unsafe characters; URL-encode them first." ;; esac
fi
for value in "$STATE_DIR" "$BIN_DIR"; do
    [ -z "$value" ] && continue
    case "$value" in /*) : ;; *) die "Installation/state paths must be absolute." ;; esac
    case "$value" in /|*/../*|*/..|*'/./'*|*[!A-Za-z0-9/._-]*) die "Use a simple absolute directory path." ;; esac
done

if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then INIT=systemd
elif command -v rc-service >/dev/null 2>&1; then INIT=openrc
elif [ -r /lib/functions/procd.sh ]; then INIT=procd
else die "No supported service manager (systemd/OpenRC/procd)."; fi

exists() {
    case "$INIT" in systemd) systemctl cat "$1" >/dev/null 2>&1 ;; *) [ -f "/etc/init.d/$1" ] ;; esac
}
active() {
    case "$INIT" in
        systemd) systemctl is-active --quiet "$SERVICE" ;;
        openrc) rc-service "$SERVICE" status >/dev/null 2>&1 ;;
        procd) "/etc/init.d/$SERVICE" running >/dev/null 2>&1 ;;
    esac
}
control() {
    case "$INIT" in
        systemd) systemctl "$1" "$SERVICE" ;;
        openrc) rc-service "$SERVICE" "$1" ;;
        procd) "/etc/init.d/$SERVICE" "$1" ;;
    esac
}
if [ -n "$SERVICE" ]; then
    exists "$SERVICE" || die "Requested service does not exist: $SERVICE"
else
    found=0
    for candidate in easytier easytier@default easytier-pro; do
        if exists "$candidate"; then SERVICE=$candidate; found=$((found + 1)); fi
    done
    [ "$found" -le 1 ] || die "Multiple EasyTier services; select one with --service."
    if [ "$found" -eq 0 ]; then SERVICE=easytier-pro; NEW_SERVICE=1; fi
fi
if [ "$NEW_SERVICE" -eq 0 ] && active; then WAS_RUNNING=1; fi

# Locate the actual running binary, or the executable declared by systemd.
DETECTED_BIN=
if [ "$NEW_SERVICE" -eq 0 ]; then
    if [ "$INIT" = systemd ]; then
        DETECTED_BIN=$(systemctl show "$SERVICE" -p ExecStart --value | sed -n 's/.*path=\([^ ;]*\).*/\1/p' | head -n 1)
    fi
    if [ -z "$DETECTED_BIN" ] || [ "${DETECTED_BIN##*/}" != easytier-core ]; then
        DETECTED_BIN=
        for proc in /proc/[0-9]*/exe; do
            exe=$(readlink "$proc" 2>/dev/null || true)
            case "$exe" in */easytier-core) if [ -n "$DETECTED_BIN" ] && [ "$exe" != "$DETECTED_BIN" ]; then die "Multiple binary paths; specify --bin-dir."; fi; DETECTED_BIN=$exe ;; esac
        done
    fi
    if [ -z "$DETECTED_BIN" ]; then DETECTED_BIN=$(command -v easytier-core || true); fi
fi
if [ -z "$BIN_DIR" ]; then
    if [ -n "$DETECTED_BIN" ]; then BIN_DIR=${DETECTED_BIN%/*}
    elif [ "$NEW_SERVICE" -eq 1 ]; then BIN_DIR=/usr/local/bin
    else die "Cannot locate existing core; supply --bin-dir."; fi
fi
case "$BIN_DIR" in /*) : ;; *) die "Binary directory must be absolute." ;; esac
case "$BIN_DIR" in /|*/../*|*/..|*[!A-Za-z0-9/._-]*) die "Unsupported binary directory." ;; esac
if [ -n "$DETECTED_BIN" ] && [ "$DETECTED_BIN" != "$BIN_DIR/easytier-core" ]; then
    die "--bin-dir differs from the existing service executable."
fi
running_binary() {
    for proc in /proc/[0-9]*/exe; do
        exe=$(readlink "$proc" 2>/dev/null || true)
        if [ "$exe" = "$BIN_DIR/easytier-core" ] || [ "$exe" = "$BIN_DIR/easytier-core (deleted)" ]; then return 0; fi
    done
    return 1
}
if [ "$WAS_RUNNING" -eq 0 ] && running_binary; then
    die "The core is running but the service reports stopped. Repair service/PID state before upgrading."
fi
if [ "$NEW_SERVICE" -eq 0 ]; then
    [ -x "$BIN_DIR/easytier-core" ] || die "Existing service binary was not found."
fi
say "platform=linux-$ARCH init=$INIT service=$SERVICE new=$NEW_SERVICE active=$WAS_RUNNING bin_dir=$BIN_DIR"
[ -e /dev/net/tun ] || say "WARNING: /dev/net/tun is absent; check host/container TUN permissions."
if [ "$CHECK" -eq 1 ]; then exit 0; fi
if [ "$NEW_SERVICE" -eq 1 ]; then
    [ -n "$WEB_URL" ] || die "A NEW node needs --web-url."
    [ ! -e /etc/easytier-pro/run ] || die "Unmanaged /etc/easytier-pro/run exists; inspect it first."
fi
for cmd in tar sha256sum awk mktemp; do command -v "$cmd" >/dev/null 2>&1 || die "Missing command: $cmd"; done

mkdir -p "$STATE_DIR"
chmod 700 "$STATE_DIR"
LOCK=$STATE_DIR/install.lock
mkdir "$LOCK" 2>/dev/null || die "Another install is running; inspect $LOCK if a previous process was killed."
WORK=$(mktemp -d) || { rmdir "$LOCK"; die "Cannot create temporary directory."; }
rollback() {
    say "Restoring previous binaries from $BACKUP" >&2
    control stop >/dev/null 2>&1 || true
    for name in easytier-core easytier-cli; do
        if [ -f "$BACKUP/$name" ]; then
            cp -p "$BACKUP/$name" "$BIN_DIR/$name.restore.$$" && mv -f "$BIN_DIR/$name.restore.$$" "$BIN_DIR/$name" || return 1
        else rm -f "$BIN_DIR/$name"; fi
    done
    if [ "$NEW_SERVICE" -eq 1 ]; then
        case "$INIT" in
            systemd) systemctl disable "$SERVICE" >/dev/null 2>&1 || true; rm -f /etc/systemd/system/easytier-pro.service; systemctl daemon-reload ;;
            openrc) rc-update del "$SERVICE" default >/dev/null 2>&1 || true; rm -f /etc/init.d/easytier-pro ;;
            procd) /etc/init.d/easytier-pro disable >/dev/null 2>&1 || true; rm -f /etc/init.d/easytier-pro ;;
        esac
        rm -f /etc/easytier-pro/run
    elif [ "$WAS_RUNNING" -eq 1 ]; then
        if ! running_binary; then control start; fi
    fi
}
finish() {
    result=$?
    trap - EXIT HUP INT TERM
    if [ "$TRANSACTION" -eq 1 ]; then
        if ! rollback; then say "ERROR: automatic rollback failed; backup=$BACKUP" >&2; fi
        result=1
    fi
    # WORK is exclusively created by mktemp above; never delete user-supplied paths.
    [ -z "$WORK" ] || rm -rf "$WORK"
    [ -z "$LOCK" ] || rmdir "$LOCK" 2>/dev/null || true
    exit "$result"
}
trap finish EXIT
trap 'exit 130' INT
trap 'exit 143' HUP TERM
fetch() {
    if command -v curl >/dev/null 2>&1; then curl --fail --location --retry 2 --connect-timeout 15 --max-time 600 --silent --show-error "$1" -o "$2"
    elif command -v wget >/dev/null 2>&1; then wget -q -T 600 -O "$2" "$1"
    else die "Install curl or wget, or pass --package-dir."; fi
}
ASSET=easytier-pro-linux-$ARCH.tar.gz
if [ -n "$PACKAGE_DIR" ]; then
    cp "$PACKAGE_DIR/$ASSET" "$WORK/$ASSET"
    cp "$PACKAGE_DIR/$ASSET.sha256" "$WORK/$ASSET.sha256"
else
    if [ "$VERSION" = latest ]; then BASE=https://github.com/$REPO/releases/latest/download
    else BASE=https://github.com/$REPO/releases/download/$VERSION; fi
    fetch "$BASE/$ASSET" "$WORK/$ASSET" || die "Pro package unavailable; see https://github.com/$REPO/releases"
    fetch "$BASE/$ASSET.sha256" "$WORK/$ASSET.sha256"
fi
expected=$(awk 'NR==1 {print $1}' "$WORK/$ASSET.sha256")
case "$expected" in *[!a-fA-F0-9]*|'') die "Invalid checksum file." ;; esac
[ "${#expected}" -eq 64 ] || die "Invalid checksum length."
actual=$(sha256sum "$WORK/$ASSET" | awk '{print $1}')
[ "$actual" = "$expected" ] || die "SHA-256 mismatch; nothing installed."
tar -tzf "$WORK/$ASSET" > "$WORK/members"
while IFS= read -r member; do
    case "$member" in easytier-core|easytier-cli|easytier-web|LICENSE|VERSION|BUILD_COMMIT) : ;; *) die "Unsafe/unexpected archive entry: $member" ;; esac
done < "$WORK/members"
tar -tvzf "$WORK/$ASSET" | awk 'substr($1,1,1) != "-" {bad=1} END {exit bad}' || die "Archive must contain regular files only."
mkdir "$WORK/unpacked"
tar -xzf "$WORK/$ASSET" -C "$WORK/unpacked" easytier-core easytier-cli
for name in easytier-core easytier-cli; do
    [ -f "$WORK/unpacked/$name" ] && [ ! -L "$WORK/unpacked/$name" ] || die "Missing binary: $name"
    chmod 755 "$WORK/unpacked/$name"
    "$WORK/unpacked/$name" --version > "$WORK/$name.version" 2>&1 || die "Package cannot execute on this host: $name"
done

# Re-running the same update must not interrupt an already matching installation.
unchanged=1
for name in easytier-core easytier-cli; do
    if [ ! -f "$BIN_DIR/$name" ] || [ "$(sha256sum "$BIN_DIR/$name" | awk '{print $1}')" != "$(sha256sum "$WORK/unpacked/$name" | awk '{print $1}')" ]; then
        unchanged=0
    fi
done
if [ "$unchanged" -eq 1 ]; then
    say "OK: core/CLI already match this package; service state unchanged, no restart."
    exit 0
fi

BACKUP=$STATE_DIR/backups/$(date -u +%Y%m%dT%H%M%SZ)-$$
mkdir -p "$BACKUP" "$BIN_DIR"
for name in easytier-core easytier-cli; do
    [ ! -L "$BIN_DIR/$name" ] || die "Refusing to replace a symlink: $BIN_DIR/$name"
    if [ -f "$BIN_DIR/$name" ]; then cp -p "$BIN_DIR/$name" "$BACKUP/$name"; fi
done
if [ "$NEW_SERVICE" -eq 0 ]; then
    case "$INIT" in systemd) systemctl cat "$SERVICE" > "$BACKUP/service.txt" ;; *) cp -p "/etc/init.d/$SERVICE" "$BACKUP/service.txt" ;; esac
fi
printf 'service=%s\ninit=%s\nbin_dir=%s\npreviously_running=%s\n' "$SERVICE" "$INIT" "$BIN_DIR" "$WAS_RUNNING" > "$BACKUP/install.txt"
printf 'package_sha256=%s\nrelease_requested=%s\n' "$actual" "$VERSION" >> "$BACKUP/install.txt"
tun_addresses() {
    command -v ip >/dev/null 2>&1 || return 0
    ip -o -4 addr show 2>/dev/null | awk '{print $2 " " $4}' | while read -r iface addr; do
        if [ -f "/sys/class/net/$iface/tun_flags" ]; then printf '%s %s\n' "$iface" "$addr"; fi
    done
}
tun_addresses > "$WORK/before-tun"
TRANSACTION=1
if [ "$WAS_RUNNING" -eq 1 ]; then
    control stop
    count=0
    while running_binary && [ "$count" -lt 10 ]; do sleep 1; count=$((count + 1)); done
    if running_binary; then die "Service did not stop the old core; refusing to start a duplicate."; fi
fi
for name in easytier-core easytier-cli; do
    cp "$WORK/unpacked/$name" "$BIN_DIR/$name.new.$$"
    chmod 755 "$BIN_DIR/$name.new.$$"
    mv -f "$BIN_DIR/$name.new.$$" "$BIN_DIR/$name"
done
if [ "$NEW_SERVICE" -eq 1 ]; then
    mkdir -p /etc/easytier-pro /var/lib/easytier-pro
    printf '#!/bin/sh\nexec %s/easytier-core -w '\''%s'\'' --hostname '\''%s'\''\n' "$BIN_DIR" "$WEB_URL" "$NODE_NAME" > /etc/easytier-pro/run
    chmod 700 /etc/easytier-pro/run
    case "$INIT" in
        systemd)
            cat > /etc/systemd/system/easytier-pro.service <<'EOF'
[Unit]
Description=EasyTier Pro managed node
Wants=network-online.target
After=network-online.target
[Service]
Type=simple
WorkingDirectory=/var/lib/easytier-pro
ExecStart=/etc/easytier-pro/run
Restart=on-failure
RestartSec=5
[Install]
WantedBy=multi-user.target
EOF
            systemctl daemon-reload; systemctl enable "$SERVICE" ;;
        openrc)
            cat > /etc/init.d/easytier-pro <<EOF
#!/sbin/openrc-run
description="EasyTier Pro managed node"
command="$BIN_DIR/easytier-core"
command_args="-w '$WEB_URL' --hostname '$NODE_NAME'"
directory="/var/lib/easytier-pro"
command_background="yes"
pidfile="/run/easytier-pro.pid"
depend() { need net; }
EOF
            chmod 700 /etc/init.d/easytier-pro; rc-update add "$SERVICE" default ;;
        procd)
            cat > /etc/init.d/easytier-pro <<'EOF'
#!/bin/sh /etc/rc.common
START=99
STOP=10
USE_PROCD=1
start_service() {
    procd_open_instance
    procd_set_param command /etc/easytier-pro/run
    procd_set_param respawn
    procd_set_param stdout 1
    procd_set_param stderr 1
    procd_close_instance
}
EOF
            chmod 755 /etc/init.d/easytier-pro; /etc/init.d/easytier-pro enable ;;
    esac
fi
if [ "$WAS_RUNNING" -eq 1 ] || [ "$NEW_SERVICE" -eq 1 ]; then
    control start
    elapsed=0; healthy=0
    while [ "$elapsed" -lt "$HEALTH_TIMEOUT" ]; do
        sleep 1; elapsed=$((elapsed + 1))
        if [ "$elapsed" -lt 3 ] || ! active; then continue; fi
        tun_addresses > "$WORK/after-tun"
        missing=0
        while IFS= read -r address; do
            grep -Fxq "$address" "$WORK/after-tun" || missing=1
        done < "$WORK/before-tun"
        if [ "$missing" -eq 0 ]; then healthy=1; break; fi
    done
    [ "$healthy" -eq 1 ] || die "Service/TUN health check failed; rolling back."
else say "Existing service was stopped; leaving it stopped."; fi
TRANSACTION=0
say "OK: installed Pro core/CLI; service=$SERVICE backup=$BACKUP"
if [ "$NEW_SERVICE" -eq 1 ]; then say "New node registered when the control server is reachable; apply a network template/IP in the console."; fi
