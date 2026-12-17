# Vix shell integration for zsh (T1038): OSC 133 marks where each prompt
# starts (A), where a command's output starts (C) and how it ended (D), and
# OSC 7 with the working directory. Loaded once per shell.
if [[ -z $__vix_integration ]]; then
  typeset -g __vix_integration=1 __vix_ran=0
  # First of the precmd hooks, so $? is still the command's.
  __vix_status() {
    local code=$?
    if (( __vix_ran )); then
      builtin printf '\e]133;D;%s\a' $code
      __vix_ran=0
    fi
    return $code
  }
  # Last of them, so a theme that rebuilds PS1 has done so. The A mark goes
  # in the prompt itself, after zsh has moved past a partial output line.
  __vix_prompt() {
    builtin printf '\e]7;file://%s%s\a' $HOST $PWD
    if [[ $PS1 != *'133;A'* ]]; then
      PS1=$'%{\e]133;A\a%}'$PS1
    fi
  }
  __vix_preexec() {
    builtin printf '\e]133;C\a'
    __vix_ran=1
  }
  precmd_functions=(__vix_status $precmd_functions __vix_prompt)
  preexec_functions+=(__vix_preexec)
fi
