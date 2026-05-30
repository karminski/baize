#!/usr/bin/env bash
# Build Baize Web UI static export + Rust release binary
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

echo "==> Building Next.js static export..."
cd "$ROOT/web"
if [[ ! -d node_modules ]]; then
  npm install
fi
npm run build

if [[ ! -f "$ROOT/web/out/index.html" ]]; then
  echo "web/out/index.html not found after build" >&2
  exit 1
fi

if [[ "${1:-}" != "--skip-rust" ]]; then
  echo "==> Building baize-cli release..."
  cd "$ROOT"
  cargo build --release -p baize-cli
  echo "Done. Run: ./target/release/baize"
else
  echo "Skipped Rust build. Static UI at web/out/"
fi
