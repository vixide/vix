# Vix shell integration for zsh (T1038), as $ZDOTDIR/.zprofile: loads the
# user's own .zprofile (login shells only).
ZDOTDIR=$VIX_USER_ZDOTDIR_NOW
[[ -f $ZDOTDIR/.zprofile ]] && builtin source $ZDOTDIR/.zprofile
VIX_USER_ZDOTDIR_NOW=$ZDOTDIR
ZDOTDIR=$VIX_ZDOTDIR
