#!/bin/sh
# M2 scene: font weight comparison (docs/m2/font-weights.png); the first line names the setup.
printf '%s\n' "$1"
printf 'The quick brown fox jumps over the lazy dog. 0123456789\n'
printf '\033[1mbold:\033[0m {}[]()<>=+-*/ ~!@#$%%^&| ink@inkwell:~ $ make\n'
printf 'ink@inkwell:~/src/inkterm $ '
sleep 30
