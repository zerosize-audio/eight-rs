#!/usr/bin/env bash
set -euo pipefail

# Check that no firmware, ROM, SysEx, EPROM or vendor PDF files are tracked or
# staged in this repository.
#
# This looks at file names only. It does not look inside submodules (vendor/FSVR
# has Yamaha's factory presets) or at tables in source code; see NOTICE.md.

REPO="${1:-.}"
cd "$REPO"

if [[ ! -d .git ]]; then
  echo "Not a git repository: $REPO" >&2
  exit 1
fi

FORBIDDEN_RE='\.(sys|rom|eprom|bin|syx|hex|s19|mid|pdf)$|^private-os/'

TRACKED="$(git ls-files | grep -iE "$FORBIDDEN_RE" || true)"
STAGED="$(git diff --cached --name-only | grep -iE "$FORBIDDEN_RE" || true)"

FAIL=0
if [[ -n "$TRACKED" ]]; then
  echo "FAIL: Forbidden firmware/ROM/PDF files are tracked in git:" >&2
  echo "$TRACKED" >&2
  FAIL=1
fi
if [[ -n "$STAGED" ]]; then
  echo "FAIL: Forbidden firmware/ROM/PDF files are staged in git:" >&2
  echo "$STAGED" >&2
  FAIL=1
fi

# Also flag any tracked binary file > 5 MB outside expected 3D CAD assets (.glb) or fonts (.ttf/.otf)
# The opening parenthesis in the case pattern is for the bash 3.2 on macOS.
LARGE="$(git ls-files | while read -r f; do
  [[ -f "$f" ]] || continue
  case "$f" in (*.glb|*.ttf|*.otf|*.woff2) continue ;; esac
  sz=$(wc -c < "$f")
  if [[ "$sz" -gt 5242880 ]]; then
    echo "$f ($sz bytes)"
  fi
done)"

if [[ -n "$LARGE" ]]; then
  echo "WARN/FAIL: Unexpected large tracked file (>5 MB, possible embedded ROM):" >&2
  echo "$LARGE" >&2
  FAIL=1
fi

if [[ "$FAIL" -ne 0 ]]; then
  exit 1
fi

echo "OK: no firmware, ROM, SysEx or PDF files are tracked or staged here (submodules not checked, see NOTICE.md)."
