#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

status=$(tailscale serve status --json)
if jq -e '(.TCP["8443"] != null) or any(.Foreground[]?; .TCP["8443"] != null)' <<<"$status" >/dev/null; then
    echo 'El puerto 8443 de Tailscale Serve ya está en uso.' >&2
    exit 1
fi

TERMINAL_DEV_LOGIN=$(tailscale status --json | jq -er '.User[.Self.UserID | tostring].LoginName | select(length > 0)')
export TERMINAL_DEV_LOGIN
cargo build --locked
TERMINAL_DEV_KEY=$(openssl rand -hex 32)
export TERMINAL_DEV_KEY
compose=(docker compose -f compose.terminal.yaml)
APP_DEBUG=false target/debug/registros_camaras2 serve --host 127.0.0.1 --port 8011 &
api=$!
stop() {
    if [[ -n ${serve:-} ]]; then kill "$serve" 2>/dev/null || true; fi
    kill "$api" 2>/dev/null || true
    "${compose[@]}" down
}
trap stop EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
"${compose[@]}" up --wait --build
kill -0 "$api"
tailscale serve --https=8443 http://127.0.0.1:7682 &
serve=$!
wait -n "$api" "$serve"
