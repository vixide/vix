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
            .t(&format!("len={}\n", data.len()));
        let token = self.token();
        let script = script
            .t(&format!("t=\"$d\"/{token}\nk="))
            .word(format!("{}-{}", token.trim_start_matches('.'), copy_label(path)).as_bytes())
            .t("\n")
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

/// The save itself (`$p` the resolved target, `$d` its directory, `$t` a
/// temp name in `$d`, `$m` the old mode, `$len` the bytes sent, `$k` a
/// unique name for files in the recovery directory).
///
/// The input is staged, in `$t` (created exclusively, `set -C`) or, when
/// `$d` cannot be written, in the recovery directory. A dropped connection
/// ends the input early and `cat` still succeeds, so the staged file must
/// hold `$len` bytes, or it is removed and the target is left alone (T1121).
///
/// The staged file is then renamed over the target, after getting its mode,
/// unless that would change what the file is (T1125, the local writer's T663
/// rule): more than one hard link, or an owner or group (`ls -ldn`) other
/// than the new file's. Then, and when `$d` cannot be written, the target is
/// written over in place: it is first opened (for appending nothing, so a
/// refusal that `[ -w ]` does not see, such as Linux's
/// `fs.protected_regular`, stops the save here), then a copy of it is kept
/// and compared (`cmp`) in
/// `${XDG_STATE_HOME:-~/.local/state}/vix/recovery` on the other side. A
/// failed write puts the copy back; if that fails too, the copy stays and its
/// path is printed.
const SAVE: &str = r#"vix_state() {
  case ${XDG_STATE_HOME:-} in
    /*) r=$XDG_STATE_HOME/vix/recovery ;;
    *) case ${HOME:-} in /*) r=$HOME/.local/state/vix/recovery ;; *) return 1 ;; esac ;;
  esac
  (umask 077; mkdir -p -- "$r") 2>/dev/null && [ -d "$r" ] && [ -w "$r" ]
}
vix_owner() { ls -ldn -- "$1" | awk 'NR == 1 {print $2, $3, $4}'; }
i=
if [ -w "$d" ]; then
  if [ -n "$m" ]; then (umask 077; set -C; : > "$t") || exit 1
  else (set -C; : > "$t") || exit 1; fi
  if [ -f "$p" ]; then
    set -- $(vix_owner "$t")
    new="1 $2 $3"
    set -- $(vix_owner "$p")
    [ "$1 $2 $3" = "$new" ] || i=1
  fi
else
  [ -e "$p" ] && [ -w "$p" ] || exit 101
  vix_state || exit 114
  t=$r/$k.upload
  (umask 077; set -C; : > "$t") || exit 114
  i=1
fi
cat > "$t" || { rm -f -- "$t"; exit 1; }
set -- $(wc -c < "$t")
[ "$1" = "$len" ] || { rm -f -- "$t"; exit 113; }
if [ -z "$i" ]; then
  if [ -n "$m" ]; then chmod "$m" "$t" || { rm -f -- "$t"; exit 1; }; fi
  mv -f -- "$t" "$p" || { rm -f -- "$t"; exit 1; }
  exit 0
fi
[ -w "$p" ] || { rm -f -- "$t"; exit 101; }
c=
if [ -f "$p" ]; then
  (: >> "$p") 2>/dev/null || { rm -f -- "$t"; exit 101; }
  vix_state || { rm -f -- "$t"; exit 114; }
  c=$r/$k.vixcopy
  (umask 077; set -C; cat "$p" > "$c") && cmp -s "$p" "$c" || { rm -f -- "$t" "$c"; exit 114; }
fi
if cat "$t" > "$p"; then rm -f -- "$t" ${c:+"$c"}; exit 0; fi
rm -f -- "$t"
[ -n "$c" ] || exit 1
if cat "$c" > "$p"; then rm -f -- "$c"; exit 115; fi
printf %s "$c"
exit 116
"#;

/// `path`'s file name, cut to what can go into another file's name: the name
/// of a recovery copy is only for a person looking through the directory.
fn copy_label(path: &Path) -> String {
    path.file_name()
        .map_or_default(|n| n.to_string_lossy())
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect()
}
