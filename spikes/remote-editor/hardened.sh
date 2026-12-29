#!/bin/bash
# Does the technique survive the hardened runtime, which notarization requires? Signs copies of the
# binary ad hoc, so this does not test notarization itself, only the restrictions that come with it.
# "strict" has no exceptions. "plugins" turns off library validation, as docs/SECURITY.md expects of
# any process that loads plugins.
cd "$(dirname "$0")" || exit 1
mkdir -p target/hardened evidence
cat >target/hardened/plugins.plist <<'X'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>com.apple.security.cs.disable-library-validation</key><true/></dict></plist>
X
cp target/debug/remote-editor target/hardened/strict
cp target/debug/remote-editor target/hardened/plugins
codesign -f -s - -o runtime target/hardened/strict 2>/dev/null
codesign -f -s - -o runtime --entitlements target/hardened/plugins.plist target/hardened/plugins 2>/dev/null
for b in strict plugins; do
    echo "$b: $(codesign -dv target/hardened/$b 2>&1 | grep -o 'flags=[^ ]*')"
    for p in fake "${1:-/Library/Audio/Plug-Ins/VST3/Vital.vst3}"; do
        log=evidence/hardened-$b-$(basename "$p" .vst3).log
        perl -e 'alarm 40; exec @ARGV' target/hardened/$b auto "$p" --part input >"$log" 2>&1 </dev/null
        printf '  %-6s exit %s, %s pass, %s fail  %s\n' "$(basename "$p" .vst3)" "$?" "$(grep -c ^PASS "$log")" "$(grep -c ^FAIL "$log")" "$(grep -m1 -E 'load failed|loaded=0' "$log" | cut -c1-200)"
    done
done
