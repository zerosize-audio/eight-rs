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
get eight-rs v0.1.2 eight-rs-0.1.2-macos-universal.zip
OLD=$(find eight-rs -name '*.clap' | head -1); NEW=$GITHUB_WORKSPACE/target/bundled/eight-rs.clap
C="1211,923 150,274"; F=$PWD/eprom.bin
for e in "POSIX path of (choose file with prompt (item 1 of argv))" "POSIX path of (choose file name with prompt (item 1 of argv) default name (item 2 of argv))"; do
  osacompile -o t.scpt -e "on run argv" -e activate -e "$e" -e "end run" && echo "script compiles"; done
answer() { # once the osascript dialog is up, type the file's path into it
  for _ in $(seq 60); do pgrep -f "choose file" >/dev/null && break; sleep 1; done
  echo "OSASCRIPT: $(pgrep -fl 'choose file' | head -1 | cut -c1-150)"; sleep 4
  osascript -e 'tell application "System Events"' -e 'keystroke "g" using {command down, shift down}' -e 'delay 2' -e "keystroke \"$F\"" -e 'delay 1' -e 'key code 36' -e 'delay 2' -e 'key code 36' -e 'end tell' 2>&1 | head -3
  sleep 2; pgrep -f "choose file" >/dev/null && echo "dialog still open" || echo "dialog answered"
}
NOPANEL=1 run old-nopanel "$OLD" "$F" $C
answer & NOPANEL=1 run new-nopanel "$NEW" "$F" $C; wait %1; pkill -f "choose file"
answer & NOPANEL=2 run new-nopanel-2nd "$NEW" "$F" $C; wait; pkill -f "choose file"
if [ "$(sw_vers -productVersion | cut -d. -f1)-$(uname -m)" != 26-x86_64 ]; then
  PICK=1 run old-pick "$OLD" "$F" $C
  PICK=1 run new-pick "$NEW" "$F" $C
  cat "$HOME/Library/Application Support"/*/settings.json "$HOME/Library/Application Support"/*/*/settings.json 2>/dev/null | head -20
else
  run new-natural "$NEW" "$F" $C
fi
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
