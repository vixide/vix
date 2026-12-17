# Vix shell integration for zsh (T1038), as $ZDOTDIR/.zshenv. Vix points
# ZDOTDIR here for its own terminals only; this file loads the user's own
# .zshenv, and the user's files are never edited.
VIX_ZDOTDIR=$ZDOTDIR
if [[ -n ${VIX_USER_ZDOTDIR+x} ]]; then ZDOTDIR=$VIX_USER_ZDOTDIR; else ZDOTDIR=$HOME; fi
[[ -f $ZDOTDIR/.zshenv ]] && builtin source $ZDOTDIR/.zshenv
# The user's .zshenv may choose another ZDOTDIR for the files after it.
VIX_USER_ZDOTDIR_NOW=$ZDOTDIR
ZDOTDIR=$VIX_ZDOTDIR
