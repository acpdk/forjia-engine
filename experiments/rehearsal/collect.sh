#!/usr/bin/env bash
# Draws the plays on this computer: collect.sh PROGRAM SCENES INPUTS OUT NAME TRAIN_SEEDS TEST_SEEDS
# Two at a time, each on two processors. The driver is the one of VK_ICD_FILENAMES.
set -eu
program=$1 scenes=$2 inputs=$3 out=$4 name=$5
half() { # processors, which half
    local i=0
    for job in $(for s in $8; do echo "train:$s"; done; for s in $9; do echo "test:$s"; done); do
        i=$((i + 1)); [ $((i % 2)) = "$2" ] || continue
        kind=${job%:*} seed=${job#*:} file="$out/$name-${job/:/-}"
        run() { taskset -c "$1" "$program" trace "$scenes/$seed.json" --inputs "$inputs" --width 640 --height 360 "${@:3}" --out "$2" >> "$out/log" 2>&1; }
        if [ "$kind" = train ]; then run "$1" "$file.txt" --every 12
        else run "$1" "$file-ratio.txt" --every 10 --shares 1,0.75,0.5; run "$1" "$file.txt"; fi
    done
}
half 0,1 0 "$@" & half 2,3 1 "$@" & wait
