#!/bin/bash
set -euo pipefail

if [[ "${1:-}" != "start" ]]; then
    exec registros_camaras2 "$@"
fi

registros_camaras2 migrate --force
registros_camaras2 schedule:work &
scheduler=$!
registros_camaras2 serve --host 0.0.0.0 --port 8000 &
server=$!

stop() {
    kill -TERM "$server" "$scheduler" 2>/dev/null || true
    wait "$server" "$scheduler" 2>/dev/null || true
}
trap stop EXIT
trap 'exit 0' TERM INT
wait -n "$server" "$scheduler" || exit $?
exit 1
