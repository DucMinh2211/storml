" Vim syntax file for StorML (*.storml, *.storml.md)
" Works immediately on buffer open and pairs with `storml-lsp` semantic tokens.

if exists("b:current_syntax")
  finish
endif

" Comments & frontmatter delimiter
syn match stormlComment "^\s*//.*$"
syn region stormlFrontmatter start="\%^---$" end="^---$"

" Node headings (`# node` and `## sub_node`)
syn match stormlHeading1 "^\s*#\s\+.*$"
syn match stormlHeading2 "^\s*##\s\+.*$"

" Decorators (`@entry`, `@hub`, `@bubble(...)`, `@fallback`)
syn match stormlDecorator "@[A-Za-z_][A-Za-z0-9_]*"

" Typst-style directives (`#if`, `#roll`, `#passive`, `#set`, `#emit`, `#require`, ...)
syn match stormlDirective "#\(if\|elif\|else\|end\|set\|emit\|roll\|on\|passive\|interject\|when\|select\|case\|default\|require\)\>"

" Divert arrows & special targets
syn match stormlArrow "->\|=>"
syn keyword stormlTarget END RETURN

" Roll outcomes & select modes
syn keyword stormlOutcome crit_success success failure crit_failure priority sequence cycle shuffle random
syn keyword stormlBool true false
syn keyword stormlOpWord in and or not

" Choice bullet (`* [..]` / `+ [..]`)
syn match stormlChoiceBullet "^\s*[*+]\ze\s*\["
syn region stormlChoiceText start="\[" end="\]" containedin=NONE contains=stormlInterp

" Narration blockquote (`> ...`)
syn match stormlNarration "^\s*>.*$" contains=stormlInterp

" Speaker prefix (`moi:` or `moi [mood: cheerful]:`)
syn match stormlSpeaker "^\s*\zs[A-Za-z_][A-Za-z0-9_]*\ze\s*\(\[[^\]]*\]\)\?\s*:"

" Interpolation `{expr}`
syn region stormlInterp matchgroup=stormlBrace start="{" end="}" contains=stormlString,stormlNumber,stormlBool,stormlOpWord,stormlGameVar,stormlFunc

" Strings, numbers, game.*, functions
syn region stormlString start=+"+ skip=+\\"+ end=+"+
syn match stormlNumber "\<\d\+\(\.\d\+\)\?\>"
syn match stormlGameVar "\<game\.[A-Za-z_][A-Za-z0-9_]*\>"
syn match stormlFunc "\<[A-Za-z_][A-Za-z0-9_]*\ze("

" Highlight links (follows active Neovim colorscheme)
hi def link stormlComment Comment
hi def link stormlFrontmatter Comment
hi def link stormlHeading1 Title
hi def link stormlHeading2 Function
hi def link stormlDecorator Special
hi def link stormlDirective Keyword
hi def link stormlArrow Operator
hi def link stormlTarget Constant
hi def link stormlOutcome Constant
hi def link stormlBool Boolean
hi def link stormlOpWord Keyword
hi def link stormlChoiceBullet Operator
hi def link stormlChoiceText String
hi def link stormlNarration SpecialComment
hi def link stormlSpeaker Type
hi def link stormlBrace Delimiter
hi def link stormlString String
hi def link stormlNumber Number
hi def link stormlGameVar Identifier
hi def link stormlFunc Function

let b:current_syntax = "storml"
