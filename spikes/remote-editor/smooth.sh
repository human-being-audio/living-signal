#!/bin/bash
# Drags one control for four seconds in each plugin, in one process and in two, taking turns so both
# see the same machine load. Reads the result off the display: a picture that is right in a window
# capture can still be frozen on screen. About five minutes. No input please.
# Usage: ./smooth.sh [name filter]
cd "$(dirname "$0")" || exit 1
cargo build --offline 2>&1 | tail -1
mkdir -p evidence
sys=/Library/Audio/Plug-Ins/VST3
plugins="fake|
$sys/Vital.vst3|--knob 148,112
$sys/Serum.vst3|--knob 234,280
$sys/Serum2.vst3|--knob 218,293
$sys/Massive X.vst3|--knob 777,239
$sys/Ozone 10.vst3|--knob 156,322 --window 1500,1000
$HOME/Library/Audio/Plug-Ins/VST3/Cutline.vst3|--knob 231,144"
echo "$plugins" | grep -i -- "${1:-.}" | while IFS='|' read -r p o; do
    name=$(basename "$p" .vst3 | tr ' ' -)
    for i in 1 2; do
        for mode in in-process separate; do
            log=evidence/smooth-$name-$mode-$i.log
            rm -f "evidence/$name-2-$mode.frames"
            # shellcheck disable=SC2086
            perl -e 'alarm 45; exec @ARGV' target/debug/remote-editor auto "$p" --part drag $o $([ $mode = in-process ] && echo --in-process) >"$log" 2>&1 </dev/null
            mv "evidence/$name-2-$mode.frames" "evidence/smooth-$name-$mode-$i.frames"
            printf '%s%s; host gap %s; load %s\n' "$(grep -o '^VOID' "$log")" "$(./frames.py "evidence/smooth-$name-$mode-$i.frames" | sed 's/^smooth-//')" "$(grep -o 'process: [0-9]* ms\|separate: [0-9]* ms' "$log" | head -1)" "$(sysctl -n vm.loadavg | cut -d' ' -f2)"
        done
    done
done
