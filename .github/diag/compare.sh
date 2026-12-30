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
echo "at start: $(uptime)"; ./p
for i in $(seq 32); do l=$(sysctl -n vm.loadavg | awk '{print int($2)}'); [ "$l" -lt 4 ] && break; sleep 15; done
echo "after waiting: $(uptime)"; ./p; ./p
for n in 1 2; do for r in vxt heliosyn eight-rs; do
  c=$(find $r -name '*.clap' | head -1); b=$(find "$c/Contents/MacOS" -type f | head -1)
  echo "=== $r $n, $(uptime | sed 's/.*load/load/')"; TIME=1 ./host "$b" "$c" "$PWD/f.bin" "$PWD/$r$n" 2>&1 | grep -E "TIMED|size|SURV|panick|DONE|fail"; done; done
./p; sleep 2
for f in *1-1.png *1-4.png; do sips -Z 1300 -s format jpeg "$f" --out s.jpg >/dev/null; echo "IMG $f $(base64 -i s.jpg | tr -d '\n')"; done
exit 0
