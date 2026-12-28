#!/usr/bin/env bash
# Starts an sshd of its own on 127.0.0.1 (no root needed) and runs the ignored test that logs in
# to it through the app's WireGuard, straight and through jump hosts.
#   e2e-ssh.sh <built chickenwing binary>
set -euo pipefail
bin=$(realpath "${1:?usage: e2e-ssh.sh BINARY}")
root=$(realpath "$(dirname "$0")/../..")
tmp=$(mktemp -d)
port=${E2E_SSHD_PORT:-20022}
trap 'kill "$(cat "$tmp/sshd.pid" 2>/dev/null)" 2>/dev/null || true; rm -rf "$tmp"' EXIT

ssh-keygen -q -t ed25519 -N '' -f "$tmp/host"
ssh-keygen -q -t ed25519 -N '' -f "$tmp/key"
cat > "$tmp/sshd_config" <<CONF
Port $port
ListenAddress 127.0.0.1
HostKey $tmp/host
PidFile $tmp/sshd.pid
AuthorizedKeysFile $tmp/key.pub
StrictModes no
UsePAM no
PasswordAuthentication no
AllowTcpForwarding yes
CONF
cat > "$tmp/config" <<CONF
Host *
  User $(id -un)
  IdentityFile $tmp/key
  IdentitiesOnly yes
  BatchMode yes
  StrictHostKeyChecking no
  UserKnownHostsFile /dev/null
  LogLevel ERROR
CONF
[ -d /run/sshd ] || sudo -n mkdir -p /run/sshd 2>/dev/null || true
"$(command -v sshd || echo /usr/sbin/sshd)" -f "$tmp/sshd_config" -E "$tmp/log"
CW_E2E_SSHD=$port CW_E2E_CONFIG="$tmp/config" CW_E2E_BIN="$bin" \
  cargo test --manifest-path "$root/src-tauri/Cargo.toml" --lib real_sshd -- --ignored --nocapture || { cat "$tmp/log"; exit 1; }
