#!/bin/bash
# Runs the scripted exercises on the test double and the installed plugins listed below.
# Parts that need no focus share a pool. Input parts run one at a time because each needs the
# keyboard, so leave the machine alone for the three minutes or so this takes.
# Usage: ./run-all.sh [name filter]     Logs and window captures land in evidence/.
cd "$(dirname "$0")" || exit 1
bin=target/debug/rune-vst3-editor
cargo build --offline 2>&1 | tail -1
mkdir -p evidence
sys=/Library/Audio/Plug-Ins/VST3
usr=$HOME/Library/Audio/Plug-Ins/VST3
# path | extra options. Text field positions are editor points for the versions in FINDINGS.md.
plugins="fake|--text 120,388
$sys/Vital.vst3|--text 67,101
$sys/Serum.vst3|
$sys/Serum2.vst3|--text 600,51,2
$sys/Massive X.vst3|
$sys/Ozone 10.vst3|--corner --window 1500,1000
$sys/FabFilter Pro-Q 4.vst3|
$usr/Cutline.vst3|--text 935,507,2"
one() { # path, part, options, slot
    local name log
    name=$(basename "$1" .vst3 | tr ' ' -)
    log=evidence/$name-$2.log
    [ "$3" = - ] && set -- "$1" "$2" "" "$4"
    # shellcheck disable=SC2086
    perl -e 'alarm 150; exec @ARGV' $bin auto "$1" --part "$2" $3 --place $(($4 * 45)),$(($4 * 35)) >"$log" 2>&1
    echo "exit $?" >>"$log"
}
export -f one
export bin
list=$(echo "$plugins" | grep -i -- "${1:-.}")
i=0
echo "$list" | while IFS='|' read -r p o; do
    for part in shape cycles; do
        [[ $part == shape && $o == *--window* ]] && continue # would cover the others, so it runs last
        printf '%s\0%s\0%s\0%s\0' "$p" "$part" "${o:--}" $((i++ % 5))
    done
done | xargs -0 -n 4 -P 5 bash -c 'one "$0" "$1" "$2" "$3"' &
sleep 4
echo "$list" | while IFS='|' read -r p o; do one "$p" input "$o" 5; done
wait
# A keyboard check is void when another app took the focus. Give those one more try on their own.
echo "$list" | while IFS='|' read -r p o; do
    grep -q ^VOID "evidence/$(basename "$p" .vst3 | tr ' ' -)-input.log" && one "$p" input "$o" 5
done
# New slots only mount while their window is visible, so these get small windows side by side.
i=0
echo "$list" | while IFS='|' read -r p o; do
    printf '%s\0%s\0%s\0%s\0' "$p" slots "--window 620,420 --place $((i % 3 * 640)),$((i / 3 % 2 * 500))" 0
    i=$((i + 1))
done | xargs -0 -n 4 -P 6 bash -c 'one "$0" "$1" "$2" "$3"'
echo "$list" | while IFS='|' read -r p o; do
    [[ $o == *--window* ]] && one "$p" shape "$o" 0
done
for f in shape cycles slots input; do
    for log in evidence/*-$f.log; do
        printf '%-28s %s pass, %s fail, %s void, %s\n' "$(basename "$log" .log)" "$(grep -c ^PASS "$log")" "$(grep -c ^FAIL "$log")" "$(grep -c ^VOID "$log")" "$(tail -1 "$log")"
    done
done
grep -HE '^(FAIL|VOID)|panicked|left in the parent|abort' evidence/*.log | sed 's#evidence/##'
