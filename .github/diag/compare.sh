#!/bin/bash
# VXT, Heliosyn and eight-rs as released, on an idle machine.
sw_vers; sysctl -n machdep.cpu.brand_string; cd "$(mktemp -d)"; D=$GITHUB_WORKSPACE/.github/diag
curl -sSL https://codeload.github.com/free-audio/clap/tar.gz/refs/tags/1.2.2 | tar xz
clang -g -fobjc-arc -Wno-deprecated-declarations -Iclap-1.2.2/include -framework Cocoa -o host "$D/host.m" || exit 1
sed -n '/^#import/,/^M$/p' "$D/panel.sh" | sed '$d' > p.m; clang -framework Cocoa -o p p.m
python3 "$D/eprom.py" "$PWD/f.bin"
for r in vxt heliosyn eight-rs; do
  u=$(curl -sSL -H "Authorization: Bearer $GH_TOKEN" "https://api.github.com/repos/zerosize-audio/$r/releases?per_page=5" | python3 -c 'import json,sys
for r in json.load(sys.stdin):
    a=[x["browser_download_url"] for x in r["assets"] if "mac" in x["name"].lower() and x["name"].endswith(".zip")]
    if a: print(a[0]); break')
  echo "$r $u"; curl -sSfL -o $r.zip "$u" && unzip -q $r.zip -d $r; find $r -name '*.clap'; xattr -dr com.apple.quarantine $r
done
H=$PWD
go() { # name plugin env clicks...
  local n=$1 r=$2 e=$3; shift 3; local c b; c=$(find $r -name '*.clap' | tail -1); b=$(find "$c/Contents/MacOS" -type f | head -1)
  echo "=== $n"; env $e ./host "$b" "$c" "$H/f.bin" "$H/$n" "$@" 2>&1 | grep -vE "^ +[0-9]+: |^ +at |^$" | cut -c1-220; echo "$n EXIT ${PIPESTATUS[0]}"; }
if [ -n "$NEW" ]; then mkdir new && cp -R "$NEW" new/; go new-inframe new "INFRAME=1 WAIT=8"; go new-nest new NEST=1 1211,923 150,274; go new-plain new A=1 1211,923 150,274; fi
for r in eight-rs heliosyn vxt; do go $r-inframe $r "INFRAME=1 WAIT=8"; done
go eight-rs-nest eight-rs NEST=1 1211,923 150,274
sleep 2
for f in *-3.png *-4.png; do [ -f "$f" ] && sips -Z 900 -s format jpeg "$f" --out s.jpg >/dev/null && echo "IMG $f $(base64 -i s.jpg | tr -d '\n')"; done
exit 0
