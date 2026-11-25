" Inkterm colour scheme for vim and neovim (written for Inkterm, no third-party code).
"
" Uses only the 16 ANSI colour indexes (ctermfg / ctermbg 0-15). Inkterm maps them through its
" own palette (paper or night), so one scheme fits both looks and follows a live colour change.
" Keywords are the red ribbon of the typewriter look; comments are quiet.
"
" The grey groups use index 8 on paper and index 7 on the dark night paper: index 8 of the night
" ink palette is 4.3:1 at the lamp centre, below the 4.5:1 of body text (docs/specs/vim-defaults.md
" holds the contrast table). The other indexes are the same on both backgrounds.

hi clear
if exists('syntax_on')
  syntax reset
endif
let g:colors_name = 'inkterm'
if exists('+termguicolors')
  set notermguicolors
endif

let s:grey = &background ==# 'dark' ? 7 : 8

" Interface
hi Normal ctermfg=NONE ctermbg=NONE cterm=NONE
execute 'hi LineNr ctermfg=' . s:grey . ' ctermbg=NONE cterm=NONE'
execute 'hi NonText ctermfg=' . s:grey . ' ctermbg=NONE cterm=NONE'
execute 'hi EndOfBuffer ctermfg=' . s:grey . ' ctermbg=NONE cterm=NONE'
hi CursorLineNr ctermfg=1 ctermbg=NONE cterm=bold
hi Visual ctermfg=NONE ctermbg=NONE cterm=reverse
hi Search ctermfg=NONE ctermbg=NONE cterm=reverse,bold
hi IncSearch ctermfg=NONE ctermbg=NONE cterm=reverse,bold
hi MatchParen ctermfg=1 ctermbg=NONE cterm=bold,underline
hi StatusLine ctermfg=NONE ctermbg=NONE cterm=reverse,bold
execute 'hi StatusLineNC ctermfg=' . s:grey . ' ctermbg=NONE cterm=reverse'
execute 'hi VertSplit ctermfg=' . s:grey . ' ctermbg=NONE cterm=reverse'
hi Pmenu ctermfg=NONE ctermbg=NONE cterm=reverse
hi PmenuSel ctermfg=1 ctermbg=NONE cterm=reverse,bold
hi Title ctermfg=4 ctermbg=NONE cterm=bold
hi Directory ctermfg=4 ctermbg=NONE cterm=bold
hi WarningMsg ctermfg=3 ctermbg=NONE cterm=bold
hi ErrorMsg ctermfg=9 ctermbg=NONE cterm=bold
hi Todo ctermfg=1 ctermbg=NONE cterm=bold,reverse

" Diff
hi DiffAdd ctermfg=2 ctermbg=NONE cterm=NONE
hi DiffDelete ctermfg=1 ctermbg=NONE cterm=NONE
hi DiffChange ctermfg=3 ctermbg=NONE cterm=NONE
hi DiffText ctermfg=3 ctermbg=NONE cterm=bold

" Syntax
execute 'hi Comment ctermfg=' . s:grey . ' ctermbg=NONE cterm=italic'
hi Constant ctermfg=2 ctermbg=NONE cterm=NONE
hi String ctermfg=2 ctermbg=NONE cterm=NONE
hi Character ctermfg=2 ctermbg=NONE cterm=NONE
hi Number ctermfg=5 ctermbg=NONE cterm=NONE
hi Boolean ctermfg=5 ctermbg=NONE cterm=NONE
hi Float ctermfg=5 ctermbg=NONE cterm=NONE
hi Identifier ctermfg=4 ctermbg=NONE cterm=NONE
hi Function ctermfg=4 ctermbg=NONE cterm=NONE
hi Statement ctermfg=1 ctermbg=NONE cterm=bold
hi Conditional ctermfg=1 ctermbg=NONE cterm=bold
hi Repeat ctermfg=1 ctermbg=NONE cterm=bold
hi Operator ctermfg=1 ctermbg=NONE cterm=bold
hi Keyword ctermfg=1 ctermbg=NONE cterm=bold
hi Exception ctermfg=1 ctermbg=NONE cterm=bold
hi PreProc ctermfg=5 ctermbg=NONE cterm=NONE
hi Include ctermfg=5 ctermbg=NONE cterm=NONE
hi Define ctermfg=5 ctermbg=NONE cterm=NONE
hi Macro ctermfg=5 ctermbg=NONE cterm=NONE
hi Type ctermfg=6 ctermbg=NONE cterm=NONE
hi StorageClass ctermfg=6 ctermbg=NONE cterm=NONE
hi Structure ctermfg=6 ctermbg=NONE cterm=NONE
hi Typedef ctermfg=6 ctermbg=NONE cterm=NONE
hi Special ctermfg=3 ctermbg=NONE cterm=NONE
hi SpecialChar ctermfg=3 ctermbg=NONE cterm=NONE
hi Delimiter ctermfg=3 ctermbg=NONE cterm=NONE
hi Tag ctermfg=3 ctermbg=NONE cterm=NONE
hi Error ctermfg=9 ctermbg=NONE cterm=bold
