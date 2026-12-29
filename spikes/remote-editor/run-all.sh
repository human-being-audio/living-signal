#!/bin/bash
# Runs the scripted checks on the test double and the plugins below, one at a time because the
# checks need the keyboard. Leave the machine alone while it runs: about five minutes for all.
# Usage: ./run-all.sh [name filter]     Logs and window captures land in evidence/.
cd "$(dirname "$0")" || exit 1
cargo build --offline 2>&1 | tail -1
mkdir -p evidence
sys=/Library/Audio/Plug-Ins/VST3
usr=$HOME/Library/Audio/Plug-Ins/VST3
# path | options. Positions are editor points for the versions in FINDINGS.md.
plugins="fake|--part shape,input,windows,fail,cycles
$sys/Vital.vst3|--text 67,101
$sys/Serum.vst3|
$sys/Serum2.vst3|--text 600,51,2
$sys/Massive X.vst3|
$sys/Ozone 10.vst3|--corner --window 1500,1000
$sys/FabFilter Pro-Q 4.vst3|
$usr/Cutline.vst3|--text 935,507,2"
echo "$plugins" | grep -i -- "${1:-.}" | while IFS='|' read -r p o; do
    name=$(basename "$p" .vst3 | tr ' ' -)
    [[ $o == *--part* ]] || o="--part shape,input,fail,cycles $o"
    # shellcheck disable=SC2086
    perl -e 'alarm 100; exec @ARGV' target/debug/remote-editor auto "$p" $o >"evidence/$name.log" 2>&1 </dev/null
    echo "exit $?" >>"evidence/$name.log"
    printf '%-20s %s pass, %s fail, %s void, %s\n' "$name" "$(grep -c ^PASS "evidence/$name.log")" "$(grep -c ^FAIL "evidence/$name.log")" "$(grep -c ^VOID "evidence/$name.log")" "$(tail -1 "evidence/$name.log")"
    grep -E '^(FAIL|VOID)|panicked|attach failed' "evidence/$name.log"
done
