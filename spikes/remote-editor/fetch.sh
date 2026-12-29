#!/bin/sh
# Fetches the pinned sources into vendor/ (about 290 MB, mostly Rune). Safe to run again.
set -e
cd "$(dirname "$0")"
fetch() { # folder, url, revision, sparse paths...
    dir=vendor/$1 url=$2 rev=$3
    shift 3
    [ "$(git -C "$dir" rev-parse HEAD 2>/dev/null)" = "$rev" ] && return
    mkdir -p "$dir"
    git -C "$dir" init -q
    git -C "$dir" remote add origin "$url" 2>/dev/null || true
    git -C "$dir" config core.hooksPath /dev/null
    git -C "$dir" sparse-checkout set --no-cone "$@"
    git -C "$dir" fetch -q --depth 1 --filter=blob:none origin "$rev"
    git -C "$dir" checkout -q FETCH_HEAD
}
vst=https://github.com/steinbergmedia
fetch pluginterfaces $vst/vst3_pluginterfaces 4f547e8e102b47de4a8b8aaf343c73b700786372 '/*'
fetch base $vst/vst3_base fcf9da0bd27a16f7f03773a3a39822f28f5c8477 '/*'
fetch public.sdk $vst/vst3_public_sdk 586dc5e6c8012c3e4b01c79389375cbe96bdb1da \
    /LICENSE.txt /source/vst/hosting/ /source/vst/utility/ /source/common/ /samples/vst-hosting/
fetch rune https://github.com/anomalyco/rune 75744cec4665b9e11516d1a69f31c588cdef3e9a \
    /crates/ /Cargo.toml /Cargo.lock /LICENSE /README.md /rust-toolchain.toml /.cargo/
for d in pluginterfaces base public.sdk rune; do echo "$d $(git -C vendor/$d rev-parse HEAD)"; done
