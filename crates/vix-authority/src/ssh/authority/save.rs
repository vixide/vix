//! The shell save (T712, T857, T1121, T1125): one script that checks, stages
//! and installs a file on the other side.

use std::io;
use std::path::Path;

use super::{Sh, ShellAuthority};
use crate::FileStat;
use crate::ssh::stat::epoch_secs;
use crate::ssh::transport::Transport;

/// What a save expects to find before it overwrites.
#[derive(Clone, Copy)]
pub(super) enum Expect<'a> {
    /// Anything: no conflict check.
    Any,
    /// No file.
    Absent,
    /// A file with this length and modification time.
    Version(&'a FileStat),
}

impl<T: Transport> ShellAuthority<T> {
    /// The atomic write, with the conflict check `expected` asks for.
    ///
    /// All of the check and the write happen in one remote script, so no
    /// other process can slip in between them (unlike the default trait
    /// method, which stats first and writes second).
    pub(super) fn write_atomic_checked(
        &self,
        path: &Path,
        data: &[u8],
        expected: Expect<'_>,
    ) -> io::Result<()> {
        let flavor = self.flavor()?;
        let mut sh =
            Sh::new()
                .set("p", path)
                .t(SAVE_RESOLVE_LINKS)
                .t("[ -d \"$p\" ] && exit 103\n\
             d=$(dirname -- \"$p\")\n\
             [ -d \"$d\" ] || exit 100\n");
        match expected {
            Expect::Any => {}
            Expect::Absent => sh = sh.t("[ -e \"$p\" ] && exit 106\n"),
            Expect::Version(stat) => {
                let mtime = stat.modified.and_then(epoch_secs);
                sh = sh
                    .t("[ -e \"$p\" ] || exit 106\ns=$(")
                    .t(flavor.command(true))
                    .t(" \"$p\") || exit 1\nset -- $s\n")
                    .t(&format!("[ \"$2\" = {} ] || exit 106\n", stat.len));
                if let Some(m) = mtime {
                    sh = sh.t(&format!("[ \"$3\" = {m} ] || exit 106\n"));
                }
            }
        }
        let script = sh
            .t("m=\nif [ -e \"$p\" ]; then m=$(")
            .t(flavor.mode_command())
            .t(" \"$p\") || exit 1; fi\n")
            .t(&format!("t=\"$d\"/{}\n", self.token()))
            .t(&format!("len={}\n", data.len()))
            .t(SAVE)
            .done();
        self.run(&script, Some(data)).map(drop)
    }
}

/// [`RESOLVE_LINKS`] for a save, with the shared-sticky-directory rule
/// that `vix_fileops::write_atomic` applies locally (T832, T857): before
/// each hop, if `$p` or any of its ancestors is a symlink in a sticky,
/// world-writable directory (such as `/tmp`) that neither this user nor the
/// directory's owner owns, the save stops with permission denied. That is
/// Linux's `fs.protected_symlinks` rule, which `readlink` does not apply, so
/// without it another remote user could swap `/tmp/notes` for
/// `/tmp/notes -> ~/.bashrc` and the save would replace `~/.bashrc`.
/// Owners come from `ls -ldn` (`$e/.` names the directory itself even when
/// `$e` is a link to it); `id -u` runs only when such a link is found.
const SAVE_RESOLVE_LINKS: &str = r#"vix_foreign() {
  q=$1
  while :; do
    case $q in */*) e=${q%/*}; [ -n "$e" ] || e=/ ;; *) e=. ;; esac
    if [ -h "$q" ]; then
      s=$(ls -ldn -- "$e/." | awk 'NR == 1 {print $1 " " $3}')
      case ${s%% *} in
        ????????w[tT]*)
          u=${u:-$(id -u)}
          o=$(ls -ldn -- "$q" | awk 'NR == 1 {print $3}')
          [ -n "$o" ] && [ "$o" != "$u" ] && [ "$o" != "${s#* }" ] && return 0 ;;
      esac
    fi
    [ "$q" = / ] || [ "$q" = . ] || [ "$e" = "$q" ] && return 1
    q=$e
  done
}
n=0
while :; do
  vix_foreign "$p" && exit 101
  [ -h "$p" ] || break
  l=$(readlink -- "$p") || exit 1
  case $l in /*) p=$l ;; *) p=$(dirname -- "$p")/$l ;; esac
  n=$((n + 1)); [ "$n" -gt 40 ] && exit 1
done
"#;

/// The save itself: a temp file created exclusively (`set -C`) next to the
/// target, filled from stdin, given the old file's mode, then renamed over
/// it. A dropped connection ends the input early and `cat` still succeeds, so
/// the temp file must hold the `$len` bytes that were sent, or it is removed
/// and the target is left alone (T1121). Without write access to the
/// directory, fall back to writing the file in place, as the local writer
/// does.
const SAVE: &str = "if [ -w \"$d\" ]; then\n\
  if [ -n \"$m\" ]; then (umask 077; set -C; : > \"$t\") || exit 1\n\
  else (set -C; : > \"$t\") || exit 1; fi\n\
  cat > \"$t\" || { rm -f -- \"$t\"; exit 1; }\n\
  set -- $(wc -c < \"$t\")\n\
  [ \"$1\" = \"$len\" ] || { rm -f -- \"$t\"; exit 113; }\n\
  if [ -n \"$m\" ]; then chmod \"$m\" \"$t\" || { rm -f -- \"$t\"; exit 1; }; fi\n\
  mv -f -- \"$t\" \"$p\" || { rm -f -- \"$t\"; exit 1; }\n\
else\n\
  [ -e \"$p\" ] && [ -w \"$p\" ] || exit 101\n\
  cat > \"$p\"\n\
fi\n";
