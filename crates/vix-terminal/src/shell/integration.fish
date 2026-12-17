# Vix shell integration for fish (T1038), run with -C after the user's own
# config. Fish 4 prints its own OSC 133 marks and OSC 7, so this adds them
# only for older fish: where each prompt starts (A), where a command's output
# starts (C) and how it ended (D). The user's files are never edited.
if not set -q __vix_integration; and string match -qr '^[0-3]\.' -- $version
    set -g __vix_integration 1
    function __vix_preexec --on-event fish_preexec
        printf '\e]133;C\a'
    end
    function __vix_postexec --on-event fish_postexec
        printf '\e]133;D;%s\a' $status
    end
    function __vix_prompt --on-event fish_prompt
        printf '\e]7;file://%s%s\a' $hostname $PWD
        printf '\e]133;A\a'
    end
end
