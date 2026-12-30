#!/bin/bash
# Released plugins, one after the other, in the test host.
sw_vers; sysctl -n machdep.cpu.brand_string; uname -m
cd "$(mktemp -d)"; D=$GITHUB_WORKSPACE/.github/diag
curl -sSL https://codeload.github.com/free-audio/clap/tar.gz/refs/tags/1.2.2 | tar xz
clang -g -fobjc-arc -Wno-deprecated-declarations -Iclap-1.2.2/include -framework Cocoa -o host "$D/host.m" || exit 1
python3 "$D/eprom.py" "$PWD/eprom.bin"
get() { curl -sSfL -o "$1.zip" "https://github.com/zerosize-audio/$1/releases/download/$2/$3" && unzip -q "$1.zip" -d "$1"; }
run() { # name clap file clicks...
  local name=$1 clap=$2 file=$3; shift 3
  echo "=================== $name"; local bin; bin=$(find "$clap/Contents/MacOS" -type f | head -1)
  xattr -dr com.apple.quarantine "$clap" 2>/dev/null
  ./host "$bin" "$clap" "$file" "$PWD/$name" "$@" 2>&1; echo "$name EXIT $?"
}
NEW=$GITHUB_WORKSPACE/target/bundled/eight-rs.clap; F=$PWD/eprom.bin
settings() { find "$HOME/Library/Application Support" -name settings.json -path '*ight*' -exec grep eprom_path {} +; }
DROP=1 run new-drop "$NEW" "$F" 1211,923; echo "SETTINGS: $(settings)"
[ "$(uname -m)" = x86_64 ] && WAIT=110 run new-natural "$NEW" "$F" 1211,923 150,274
sleep 3
for r in ~/Library/Logs/DiagnosticReports/host*.ips; do [ -e "$r" ] || continue
  echo "--- $r"; python3 - "$r" <<'P'
import json, sys
head, body = open(sys.argv[1]).read().split("\n", 1); d = json.loads(body)
print(d.get("exception"), d.get("termination"), d.get("asi"), d.get("lastExceptionBacktrace") and "has exception backtrace")
imgs = d["usedImages"]
def show(fs):
    for f in fs[:45]: print("  ", imgs[f["imageIndex"]].get("name"), f.get("symbol", hex(f["imageOffset"])), f.get("symbolLocation"))
if d.get("lastExceptionBacktrace"): print("exception:"); show(d["lastExceptionBacktrace"])
t = d["threads"][d.get("faultingThread", 0)]; print("thread", d.get("faultingThread"), t.get("name"), t.get("queue")); show(t["frames"])
P
done
for p in *-[1-4].png; do sips -Z 700 -s format jpeg -s formatOptions 40 "$p" --out s.jpg >/dev/null; echo "IMG $p $(base64 -i s.jpg | tr -d '\n')"; done
