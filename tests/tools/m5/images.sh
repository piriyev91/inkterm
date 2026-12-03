#!/bin/sh
# M5 image protocols (FR-IMG-1..4), acceptance helper.
#
#   sh tests/tools/m5/images.sh            headless tests of the image path (default, `test`)
#   sh tests/tools/m5/images.sh scene [kitty|sixel|iterm2|scroll|all]
#                                          print the protocol sequences; run it INSIDE Inkterm
#   sh tests/tools/m5/images.sh png [FILE] write the sample PNG (default /tmp/inkterm-sample.png)
#   sh tests/tools/m5/images.sh shot [PNG] render the scene in a real Inkterm window to a PNG
#                                          (default /tmp/inkterm-images.png), then quit
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
mode=${1:-test}

# A 64 x 48 PNG (gradient with a border) from the standard library only.
png() {
    python3 -I - <<'PY'
import struct, sys, zlib
w, h = 64, 48
rows = b""
for y in range(h):
    rows += b"\x00"
    for x in range(w):
        edge = x in (0, w - 1) or y in (0, h - 1)
        rows += bytes((255, 255, 255, 255) if edge else (x * 4, y * 5, 160, 255))
def chunk(t, d):
    c = struct.pack(">I", len(d)) + t + d
    return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
sys.stdout.buffer.write(
    b"\x89PNG\r\n\x1a\n"
    + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(rows))
    + chunk(b"IEND", b"")
)
PY
}

b64() { base64 | tr -d '\n'; }

kitty() {
    # Transmit and display (a=T) a PNG (f=100), 4 KiB chunks, no reply (q=2).
    data=$(png | b64)
    printf 'kitty graphics (a=T, f=100):\n'
    first=1
    while [ -n "$data" ]; do
        chunk=$(printf '%s' "$data" | cut -c1-4096)
        data=$(printf '%s' "$data" | cut -c4097-)
        more=0
        [ -n "$data" ] && more=1
        if [ $first -eq 1 ]; then
            printf '\033_Ga=T,f=100,q=2,m=%s;%s\033\\' "$more" "$chunk"
            first=0
        else
            printf '\033_Gm=%s;%s\033\\' "$more" "$chunk"
        fi
    done
    printf '\nafter the kitty image\n'
}

iterm2() {
    printf 'iTerm2 inline image (OSC 1337 File=):\n'
    size=$(png | wc -c | tr -d ' ')
    printf '\033]1337;File=inline=1;size=%s;width=12:%s\a' "$size" "$(png | b64)"
    printf '\nafter the iTerm2 image\n'
}

sixel() {
    # 16 x 30 pixels, one red register, repeat introducer.
    printf 'sixel:\n'
    printf '\033P7;1q#0;2;100;0;0#0'
    for band in 0 1 2 3 4; do
        printf '!16~'
        [ $band -lt 4 ] && printf '-'
    done
    printf '\033\\'
    printf '\nafter the sixel\n'
}

scroll() {
    # Image, then enough lines that its top rows leave the viewport.
    kitty
    i=0
    while [ $i -lt 8 ]; do
        printf 'scroll line %s\n' "$i"
        i=$((i + 1))
    done
}

case $mode in
test)
    cd "$root"
    cargo test -p inkterm-app image_e2e
    cargo test -p inkterm-app convert::tests::images
    cargo test -p inkterm-app images_section_reaches_the_terminal_config
    # Each filter must list at least one test (D-R1-24): a typo would silently drop tests.
    for f in t_img:: t_img_core::; do
        out=$(cargo test -p inkterm-term --test it -- --list --format terse "$f") || { echo "images.sh: build or list failed for filter $f"; exit 1; }
        n=$(printf '%s\n' "$out" | grep -c ': test$' || true)
        [ "$n" -gt 0 ] || { echo "images.sh: filter $f matches no test"; exit 1; }
    done
    cargo test -p inkterm-term --test it -- t_img:: t_img_core::
    cargo test -p inkterm-render --test it t_images::
    ;;
scene)
    case ${2:-all} in
    kitty) kitty ;;
    sixel) sixel ;;
    iterm2) iterm2 ;;
    scroll) scroll ;;
    all)
        kitty
        sixel
        iterm2
        ;;
    *)
        echo "usage: $0 scene [kitty|sixel|iterm2|scroll|all]" >&2
        exit 2
        ;;
    esac
    ;;
png)
    # Write the sample PNG for icat / imgcat / img2sixel.
    png >"${2:-/tmp/inkterm-sample.png}"
    echo "wrote ${2:-/tmp/inkterm-sample.png}"
    ;;
hold)
    # The scene, then the window stays alive (for `shot`).
    sh "$0" scene all
    sleep 30
    ;;
shot)
    out=${2:-/tmp/inkterm-images.png}
    cd "$root"
    cargo build -p inkterm-app
    # The app is single-instance: quit a running Inkterm first.
    target/debug/inkterm --shot-after 3000 "$out" -e sh "$here/images.sh" hold
    echo "wrote $out"
    ;;
*)
    echo "usage: $0 [test|scene [kitty|sixel|iterm2|scroll|all]|png [FILE]|hold|shot [PNG]]" >&2
    exit 2
    ;;
esac
