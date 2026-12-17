# Vix shell integration for zsh (T1038), as $ZDOTDIR/.zshrc: loads the
# user's own .zshrc, gives ZDOTDIR back (so .zlogin and any nested zsh read
# the user's files), then adds the prompt and command marks.
ZDOTDIR=$VIX_USER_ZDOTDIR_NOW
[[ -f $ZDOTDIR/.zshrc ]] && builtin source $ZDOTDIR/.zshrc
if [[ -z ${VIX_USER_ZDOTDIR+x} && $ZDOTDIR == $HOME ]]; then
  builtin unset ZDOTDIR
fi
builtin source $VIX_ZDOTDIR/vix-integration.zsh
builtin unset VIX_ZDOTDIR VIX_USER_ZDOTDIR VIX_USER_ZDOTDIR_NOW
