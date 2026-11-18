#!/bin/bash
# Renders docs/reference/compare-bottom-mock9.png: the owner's design mock | the app's default
# bottom model (no floor, as dark as the mock, Q17) | the midway gates floor | the strict gates
# floor, and a close-up of the top-left and bottom-centre of all four at the
# same scale (...-closeup.png). Needs a release build and ImageMagick.
set -euo pipefail
cd "$(dirname "$0")/../../.."
out=${1:-docs/reference/compare-bottom-mock9.png}
close=${out%.png}-closeup.png
tmp=$(mktemp -d)
bin=target/release/inkterm
common=(--render-occluded --focus on --no-flicker --cols 78 --rows 26 --font-size 15)
shot() { "$bin" "${common[@]}" "$@" -e /bin/sh tests/tools/bottom/mock9.sh >/dev/null; }
shot --shot-after 2500 "$tmp/default.png"
shot --lamp-gates midway --shot-after 2500 "$tmp/midway.png"
shot --lamp-gates strict --shot-after 2500 "$tmp/strict.png"
w=$(magick identify -format '%w' "$tmp/strict.png"); h=$(magick identify -format '%h' "$tmp/strict.png")
magick docs/reference/design-mock-9.webp -resize "x$h" "$tmp/mock.png"
label() { magick "$1" -gravity north -background '#15100E' -splice 0x44 -fill '#E6DAC6' -font Helvetica -pointsize 26 -annotate +0+8 "$2" "$3"; }
label "$tmp/mock.png" "design mock 9 (owner)" "$tmp/l0.png"
label "$tmp/default.png" "default: no floor (as the mock)" "$tmp/l1.png"
label "$tmp/midway.png" "midway gates 4.5 / 3.0" "$tmp/l2.png"
label "$tmp/strict.png" "strict gates 7 / 4.5" "$tmp/l3.png"
magick "$tmp/l0.png" "$tmp/l1.png" "$tmp/l2.png" "$tmp/l3.png" -background '#15100E' -splice 12x0 +append "$out"
# Close-ups: mock paper scaled to the app window width; top-left and bottom-centre.
magick docs/reference/design-mock-9.webp -crop 1284x990+24+62 +repage -resize "${w}x" "$tmp/mp.png"
mh=$(magick identify -format '%h' "$tmp/mp.png")
cw=$((w * 2 / 5)); ch=$((h / 4)); cx=$(((w - cw) / 2))
row=()
for top in tl bc; do
    parts=()
    for img in mp default midway strict; do
        if [ "$top" = tl ]; then y=$([ "$img" = mp ] && echo 0 || echo 56); x=0
        else y=$(( $([ "$img" = mp ] && echo "$mh" || echo "$h") - ch )); x=$cx; fi
        magick "$tmp/$img.png" -crop "${cw}x${ch}+$x+$y" +repage "$tmp/c-$top-$img.png"
        parts+=("$tmp/c-$top-$img.png")
    done
    magick "${parts[@]}" -background '#15100E' -splice 12x0 +append "$tmp/row-$top.png"
    row+=("$tmp/row-$top.png")
done
magick "${row[@]}" -background '#15100E' -splice 0x12 -append "$close"
rm -rf "$tmp"
echo "wrote $out and $close (columns: mock, default, midway, strict)"
