#!/usr/bin/env bash
# Rebuild assets/sounds/mech_*.wav from the recorded source (SPEC sound-pack 4, D171, D173).
#
#   tools/sounds/import-mechanical.sh            cut with tools/sounds/mechanical-cuts.toml and
#                                                write assets/sounds/mech_*.wav, then print the
#                                                ASSETS.md rows (file, source, cut range, pitch, gain, SHA-256)
#   tools/sounds/import-mechanical.sh propose    write a proposed cut list to stdout (stderr: the
#                                                measurements); changes nothing in the repository
#
# The source recording lives in the git-ignored assets/sounds-src/ (never copied into the
# repository, never committed). Its SHA-256 is checked against the value recorded in
# assets/ASSETS.md (source block S1) before it is read for anything else; only a regular file
# (no symlink) directly in that directory is accepted. All intermediate files go to a temporary
# directory that is removed on exit. Needs macOS (`afconvert`, `shasum`) and cargo; the
# conversion step is reproducible only on the macOS version recorded in ASSETS.md.
set -euo pipefail

mode="${1:-build}"
case "$mode" in build | propose) ;; *)
  echo "usage: $0 [build|propose]" >&2
  exit 2
  ;;
esac

root="$(cd "$(dirname "$0")/../.." && pwd)"
src_dir="$root/assets/sounds-src"
src_name="400167__majod__mechanical-keyboard-cherry-mx-brown.flac"
src="$src_dir/$src_name"
assets_md="$root/assets/ASSETS.md"
cuts="$root/tools/sounds/mechanical-cuts.toml"
out_dir="$root/assets/sounds"

# Expected hash: the "SHA-256 (original)" row of the ASSETS.md block that names this file.
expected="$(awk -v name="$src_name" '
  index($0, name) { seen = 1 }
  seen && /SHA-256 \(original\)/ {
    if (match($0, /[0-9a-f]{64}/)) { print substr($0, RSTART, RLENGTH); exit }
  }' "$assets_md")"
if [[ ! "$expected" =~ ^[0-9a-f]{64}$ ]]; then
  echo "import-mechanical: no SHA-256 for $src_name in $assets_md" >&2
  exit 1
fi

# Regular files only: refuse symlinks (the file or its directory) and anything else.
if [[ -L "$src_dir" || -L "$src" || ! -f "$src" ]]; then
  echo "import-mechanical: $src must be a regular file in a real directory" >&2
  exit 1
fi

tmp="$(mktemp -d "${TMPDIR:-/tmp}/inkterm-mech.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

# Work on one private copy so the hash that was checked is the content that is converted.
cp -P "$src" "$tmp/source.flac"
actual="$(shasum -a 256 "$tmp/source.flac" | awk '{print $1}')"
if [[ "$actual" != "$expected" ]]; then
  echo "import-mechanical: SHA-256 mismatch for $src_name" >&2
  echo "  expected $expected" >&2
  echo "  actual   $actual" >&2
  exit 1
fi

# Mono 16-bit PCM 48 kHz (stereo mixed down, resampling at the highest quality).
afconvert -f WAVE -d LEI16@48000 -c 1 --mix -r 127 --src-complexity bats "$tmp/source.flac" "$tmp/source.wav"

cd "$root"
if [[ "$mode" == propose ]]; then
  cargo run -q -p inkterm-audio --bin trim-sounds -- --propose --source "$tmp/source.wav"
  exit 0
fi

cargo run -q -p inkterm-audio --bin trim-sounds -- \
  --source "$tmp/source.wav" --cuts "$cuts" --out "$out_dir" >"$tmp/written.tsv"

# ASSETS.md rows for the files just written (file, source, cut range, pitch, gain, SHA-256).
while IFS=$'\t' read -r name start end _bytes pitch gain_db; do
  hash="$(shasum -a 256 "$out_dir/$name" | awk '{print $1}')"
  printf '| `%s` | S1 | %s..%s | x%s | %s dB | `%s` |\n' "$name" "$start" "$end" "$pitch" "$gain_db" "$hash"
done <"$tmp/written.tsv"
