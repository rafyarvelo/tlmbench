#!/usr/bin/env bash
# Reads every file of a stress folder (`tlmbench-gen --stress`) with the CLI, timed: `info` (opening it: a CSV or
# Parquet file is read into the cache here) and `query stats` (builds the pyramid the charts draw from, then reads every
# value; each packet type of a file in turn), each file with a cache of its own so nothing is reused. Prints one line a file and what `info` noted; compare with
# expected.json. Usage: tools/gen/stress-read.sh <stress folder> [tlmbench binary]
set -uo pipefail
dir=${1:?usage: stress-read.sh <stress folder> [tlmbench binary]}
bin=${2:-target/release/tlmbench}
cache=$(mktemp -d)
trap 'rm -rf "$cache"' EXIT
secs() { python3 -c 'import sys,time;print(f"{time.time()-float(sys.argv[1]):.2f}")' "$1"; }
printf '%-32s %10s %8s %8s  %s\n' file MB open_s stats_s result
find "$dir" -path '*/.tlmbench' -prune -o -type f \( -name '*.csv' -o -name '*.parquet' -o -name '*.bin' \) -print | sort |
while read -r f; do
    rel=${f#"$dir"/}
    mb=$(( $(wc -c < "$f") / 1000000 ))
    c="$cache/${rel//\//_}"
    t=$(date +%s.%N)
    out=$("$bin" info --cache "$c" "$f" 2>&1); code=$?
    open=$(secs "$t")
    build=-
    if [ $code -eq 0 ]; then
        parts=$(sed -n 's/^.* · \([^ ]*\)$/\1/p' <<< "$out")
        t=$(date +%s.%N)
        if [ -z "$parts" ]; then
            "$bin" query stats --cache "$c" "$f" > /dev/null 2>&1 || code=$?
        else
            for p in $parts; do "$bin" query stats --type "$p" --cache "$c" "$f" > /dev/null 2>&1 || code=$?; done
        fi
        build=$(secs "$t")
    fi
    samples=$(grep -E '^ +Samples' <<< "$out" | awk '{print $2}' | paste -sd+ -)
    printf '%-32s %10s %8s %8s  exit %s, samples %s\n' "$rel" "$mb" "$open" "$build" "$code" "${samples:-?}"
    grep -E '^ +Note|^tlmbench:' <<< "$out" | sed 's/^ */    /' | cut -c1-160
    rm -rf "$c"
done
