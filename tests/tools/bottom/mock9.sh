#!/bin/sh
# Prints a shell session like the owner's design mock (docs/reference/design-mock-9.webp):
# ls -la, git status, git log, cargo build. Used by tests/tools/bottom/compare.sh.
B=$(printf '\033[1m'); R=$(printf '\033[0m'); BR=$(printf '\033[33m'); RD=$(printf '\033[31m')
GR=$(printf '\033[32m')
P="${B}ink@desk${R} ~/src/inkterm ${BR}(main)${R} \$ "
printf 'Last login: Mon Nov 16 09:12:44 on ttys002\r\n'
printf '%sls -la\r\n' "$P"
printf 'total 96\r\n'
printf 'drwxr-xr-x  10 ink  staff   320 Nov 16 09:10 .\r\n'
printf 'drwxr-xr-x   6 ink  staff   192 Nov 12 18:02 ..\r\n'
printf -- '-rw-r--r--   1 ink  staff    24 Nov 16 08:41 .gitignore\r\n'
printf -- '-rw-r--r--   1 ink  staff  2210 Nov 16 09:02 Cargo.toml\r\n'
printf 'drwxr-xr-x   5 ink  staff   160 Nov 16 09:05 %scrates%s\r\n' "$B" "$R"
printf 'drwxr-xr-x   4 ink  staff   128 Nov 16 09:06 %sdocs%s\r\n' "$B" "$R"
printf -- '-rw-r--r--   1 ink  staff  1043 Nov 16 09:07 justfile\r\n'
printf -- '-rwxr-xr-x   1 ink  staff   409 Nov 16 09:08 %s%srender.sh%s\r\n' "$B" "$GR" "$R"
printf '%sgit status -sb\r\n' "$P"
printf '## %smain%s...%sorigin/main%s [ahead 1]\r\n' "$GR" "$R" "$RD" "$R"
printf ' %sM%s crates/render/src/lamp.rs\r\n' "$RD" "$R"
printf '%s??%s docs/look/\r\n' "$RD" "$R"
printf '%sgit log --oneline -3\r\n' "$P"
printf '%s3f2a91c (%sHEAD -> main%s%s)%s feat(render): lamp field and ink map\r\n' "$BR" "$B" "$R" "$BR" "$R"
printf '%s9b0e7d4%s feat(render): glyph atlas with ink perturbation\r\n' "$BR" "$R"
printf '%s51cc0a2%s chore: workspace scaffold and deny config\r\n' "$BR" "$R"
printf '%scargo build --release\r\n' "$P"
printf '    %s%sFinished%s `release` profile [optimized] target(s) in 4.82s\r\n' "$B" "$GR" "$R"
printf '%s' "$P"
sleep 30
