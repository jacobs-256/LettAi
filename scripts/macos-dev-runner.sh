#!/bin/sh
# Keep the native app at the runner PID so Tauri watch can terminate it directly.
set -eu

runtime=$1
signer=$2
binary=$3
shift 3

launched=$("$runtime" "$signer" --sign-development "$binary")
# An empty reply keeps the original binary, which the runner tests rely on.
if [ -z "$launched" ]; then
  launched=$binary
fi
exec "$launched" "$@"
