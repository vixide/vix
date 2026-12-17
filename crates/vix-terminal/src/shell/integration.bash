# Vix shell integration for bash (T1038), run with --init-file in place of
# ~/.bashrc: loads ~/.bashrc as bash would have, then adds OSC 133 marks where
# each prompt starts (A), where a command's output starts (C) and how it
# ended (D), and OSC 7 with the working directory. The user's files are
# never edited.
if [ -r ~/.bashrc ]; then
  . ~/.bashrc
fi
if [ -z "$__vix_integration" ]; then
  __vix_integration=1
  __vix_ran=0
  __vix_at_prompt=0
  # First in PROMPT_COMMAND, so $? is still the command's.
  __vix_status() {
    local code=$?
    __vix_at_prompt=0
    if [ "$__vix_ran" = 1 ]; then
      builtin printf '\e]133;D;%s\a' "$code"
      __vix_ran=0
    fi
    return $code
  }
  # Last in PROMPT_COMMAND, so a prompt rebuilt there keeps the A mark.
  __vix_prompt() {
    builtin printf '\e]7;file://%s%s\a' "$HOSTNAME" "$PWD"
    case "$PS1" in
      *'133;A'*) ;;
      *) PS1='\[\e]133;A\a\]'"$PS1" ;;
    esac
    __vix_at_prompt=1
  }
  if [ "${BASH_VERSINFO[0]}" -gt 4 ] || { [ "${BASH_VERSINFO[0]}" = 4 ] && [ "${BASH_VERSINFO[1]}" -ge 4 ]; }; then
    # PS0 is printed once a command line is read; the subscript sets the
    # flag in this shell, since prompts are expanded here, not in a subshell.
    PS0="$PS0"$'\e]133;C\a''${__vix_none[__vix_ran=1]}'
  elif [ -z "$(trap -p DEBUG)" ]; then
    # Bash before 4.4 has no PS0: the first command after the prompt marks it.
    __vix_preexec() {
      if [ "$__vix_at_prompt" = 1 ] && [ "$BASH_COMMAND" != __vix_status ]; then
        __vix_at_prompt=0
        __vix_ran=1
        builtin printf '\e]133;C\a'
      fi
    }
    trap '__vix_preexec' DEBUG
  fi
  if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
    PROMPT_COMMAND=(__vix_status "${PROMPT_COMMAND[@]}" __vix_prompt)
  else
    PROMPT_COMMAND=$'__vix_status\n'"${PROMPT_COMMAND}"$'\n__vix_prompt'
  fi
fi
