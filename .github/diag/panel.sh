#!/bin/bash
# How does the file panel behave outside any plugin, over time?
sw_vers; sysctl -n machdep.cpu.brand_string; uptime
cd "$(mktemp -d)"
cat > p.m <<'M'
#import <Cocoa/Cocoa.h>
int main(void) { @autoreleasepool { [NSApplication sharedApplication]; [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular]; [NSApp finishLaunching];
  for (int i = 0; i < 4; i++) { NSDate *t = NSDate.date; id p = [NSOpenPanel openPanel]; printf("openPanel %d: %s after %.1f s\n", i, p ? "ok" : "NULL", -t.timeIntervalSinceNow); fflush(stdout); if (p) break; } } return 0; }
M
clang -framework Cocoa -o p p.m
( log stream --style compact --predicate 'process CONTAINS[c] "PanelService" OR eventMessage CONTAINS[c] "PanelService" OR (process == "p" AND messageType >= 16)' > panel.log 2>&1 & )
sleep 1; T=$SECONDS
osascript -e 'POSIX path of (choose file with prompt "test")' > osa.out 2>&1 & O=$!
shot() { screencapture -x s.png; sips -Z 700 -s format jpeg s.png --out s.jpg >/dev/null; echo "IMG $1.png $(base64 -i s.jpg | tr -d '\n')"; }
for w in 15 40 40 40; do sleep $w; echo "osascript at $((SECONDS-T)) s: $(kill -0 $O 2>/dev/null && echo running || echo "ended: $(cat osa.out)")"; shot "osa-$((SECONDS-T))"; ps axo pid,etime,stat,command | grep -i "panelservice" | grep -v grep | cut -c1-200; done
kill $O 2>/dev/null
./p
echo "--- log"; grep -v "User Defaults" panel.log | cut -c1-260 | head -60
echo "--- launchd"; log show --last 5m --style compact --predicate 'process == "launchd" AND eventMessage CONTAINS[c] "openAndSave"' 2>/dev/null | cut -c1-260 | head -25
exit 0
