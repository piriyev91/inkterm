#!/bin/sh
# M2 scene: vim with a 24-bit colour scheme (docs/m2/lamp-vim-colors*.png).
cd "$(dirname "$0")/../../.." || exit 1
exec vim -u NONE -i NONE -N -n -c 'syntax on' -c 'set termguicolors number cursorline laststatus=2' \
    -c 'colorscheme retrobox' -c 'set background=light' -c 'call cursor(30, 9)' \
    crates/inkterm-render/src/skin.rs
