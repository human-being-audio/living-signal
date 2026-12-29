#!/bin/sh
# Stands in for plugin-worker, and only knows how to scan. Every file holds the
# answer that is given for it, and a bundle holds it as `code`. `FILE.log` gets a
# line whenever somebody asks. The answer waits while there is a `FILE.hold`, but
# never longer than about 20 seconds.

length() {
    dd bs=1 count=4 2>/dev/null | od -An -tu4 | tr -d ' \n'
}

words=$(length)
length >/dev/null
order=$(dd bs=1 count="$words" 2>/dev/null)
path=${order#*\"path\":\"}
path=${path%%\"*}

echo asked >>"$path.log"
tries=0
while [ -e "$path.hold" ] && [ "$tries" -lt 200 ]; do
    sleep 0.1
    tries=$((tries + 1))
done
for code in "$path"/Contents/*/code; do
    [ -e "$code" ] && path=$code
done
cat "$path" >&0
