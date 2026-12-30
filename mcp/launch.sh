#!/bin/sh
# Starts the acorde executable for this machine. MCPB manifests can select by
# operating system but not by processor, so macOS and Linux share this script.
set -eu
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
case "$(uname -s)" in
  Darwin) os=apple-darwin ;;
  Linux) os=unknown-linux-musl ;;
  *) echo "acorde: unsupported system $(uname -s)" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  arm64 | aarch64) arch=aarch64 ;;
  x86_64 | amd64) arch=x86_64 ;;
  *) echo "acorde: unsupported processor $(uname -m)" >&2; exit 1 ;;
esac
exe="$dir/acorde-$arch-$os"
# Some clients drop the executable bit when they unpack the bundle.
[ -x "$exe" ] || chmod +x "$exe"
exec "$exe" "$@"
