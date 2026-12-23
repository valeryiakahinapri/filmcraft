#!/usr/bin/env bash
# Deploy the built web distribution to the IM-sandbox preview (Next.js public/filmcraft).
#
# The preview app (the Next.js scaffold at /home/z/my-project) embeds the editor in an
# iframe (src/app/page.tsx) and serves the WASM module through its /wasm-module route
# (src/app/wasm-module/route.ts) with the precompressed Brotli variant. This script:
#   1. copies cargo xtask web's target/web/dist into the scaffold's public/filmcraft,
#   2. rewrites the glue's relative module URL to that immutable /wasm-module?v=<build>
#      alias (the stock index.html resolves filmcraft_web_bg.wasm relative to the page,
#      which the Next.js dev server would serve uncompressed: 54 MB instead of 12 MB),
#   3. precompresses the wasm with Brotli q11 / 16 MiB window (the measured minimum,
#      packaging/web/README.md) for that route,
#   4. adds the packaging hosting files (_headers, .htaccess, HOSTING.md, licences).
#
# Usage: packaging/web/deploy-preview.sh [DIST=target/web/dist] [DEST=/home/z/my-project/public/filmcraft]
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DIST="${1:-$HERE/target/web/dist}"
DEST="${2:-/home/z/my-project/public/filmcraft}"

[[ -f "$DIST/index.html" ]] || { echo "error: $DIST/index.html missing (run cargo xtask web first)" >&2; exit 1; }

rm -rf "$DEST"
mkdir -p "$DEST"
cp -R "$DIST/." "$DEST/"

# The build hash the xtask baked into `const build = "<16 hex>"` (the asset URLs are
# derived from it at runtime: filmcraft_web.js?v=<build>).
BUILD="$(sed -n 's/^ *const build = "\([0-9a-f]\{16\}\)";.*/\1/p' "$DEST/index.html" | head -1)"
[[ -n "$BUILD" ]] || { echo "error: no ?v=<build> hash found in index.html" >&2; exit 1; }

# Point init() at the brotli-serving route alias.
python3 - "$DEST/index.html" "$BUILD" << 'EOF'
import sys
path, build = sys.argv[1], sys.argv[2]
html = open(path).read()
old = 'module_or_path: new URL("filmcraft_web_bg.wasm" + v, location.href)'
new = f'module_or_path: "/wasm-module?v={build}"'
if old not in html:
    raise SystemExit("error: expected module_or_path line not found in index.html")
open(path, "w").write(html.replace(old, new))
EOF
echo "module alias: /wasm-module?v=$BUILD"

# Precompress the wasm: Brotli quality 11 with the 16 MiB window (lgwin 24).
python3 - "$DEST/filmcraft_web_bg.wasm" << 'EOF'
import brotli, os, sys
src = sys.argv[1]
data = open(src, "rb").read()
open(src + ".br", "wb").write(brotli.compress(data, quality=11, lgwin=24))
print(f"wasm.br: {len(data):,} -> {os.path.getsize(src + '.br'):,} bytes")
EOF

# Packaging hosting files, licences and docs (packaging/web/package.sh parity).
cp "$HERE/packaging/web/_headers" "$HERE/packaging/web/.htaccess" "$DEST/"
cp "$HERE/packaging/web/README.md" "$DEST/HOSTING.md"
cp "$HERE/LICENSE-APACHE" "$HERE/LICENSE-MIT" "$HERE/NOTICE" "$HERE/README.md" "$DEST/"

echo "deployed: $DEST"
ls -la "$DEST" | head -20
