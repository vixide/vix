//! The `--doctor` / Help → Run Diagnostics row naming the global allocator
//! (T1056; spec/main-rs-and-lib-rs-boilerplate).
//!
//! The static MUSL build replaces musl's slow malloc with jemalloc
//! (`tikv-jemallocator`, declared in the binary). This row says which
//! allocator the build uses and, on MUSL, reads jemalloc's own statistics
//! through `tikv-jemalloc-ctl`: the bytes the program has allocated and the
//! bytes of physical memory jemalloc holds, so a memory report says which
//! allocator it is about. Other builds use the platform allocator, which has
//! no such statistics.

/// The allocator row of `--doctor` for this build.
#[must_use]
pub fn doctor_check() -> vix_doctor::Check {
    vix_doctor::Check {
        name: t!("doctor.name_allocator").to_string(),
        status: vix_doctor::Status::Pass,
        detail: detail(),
    }
}

/// The row's detail on MUSL: jemalloc and its statistics, read fresh (an
/// `epoch` advance refreshes jemalloc's cached totals first).
#[cfg(target_env = "musl")]
fn detail() -> String {
    use tikv_jemalloc_ctl::{epoch, stats};
    let read = || -> Result<(usize, usize), tikv_jemalloc_ctl::Error> {
        epoch::advance()?;
        Ok((stats::allocated::read()?, stats::resident::read()?))
    };
    match read() {
        Ok((allocated, resident)) => jemalloc_detail(allocated, resident, &rust_i18n::locale()),
        Err(e) => t!("doctor.allocator_jemalloc_no_stats", error = e.to_string()).to_string(),
    }
}

/// The row's detail elsewhere: the platform's own allocator.
#[cfg(not(target_env = "musl"))]
fn detail() -> String {
    t!("doctor.allocator_system").to_string()
}

/// The jemalloc detail for `allocated` and `resident` bytes, sized for
/// `locale` (a comma decimal separator where the locale uses one).
#[must_use]
pub fn jemalloc_detail(allocated: usize, resident: usize, locale: &str) -> String {
    let size = |n: usize| {
        vix_byte_size::human_bytes_for_locale(u64::try_from(n).unwrap_or(u64::MAX), locale)
    };
    t!(
        "doctor.allocator_jemalloc",
        allocated = size(allocated),
        resident = size(resident)
    )
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The row is named and always passes: it reports, it does not judge.
    #[test]
    fn row_is_named_and_passes() {
        let check = doctor_check();
        assert_eq!(check.name, t!("doctor.name_allocator"));
        assert_eq!(check.status, vix_doctor::Status::Pass);
        assert_ne!(check.detail, "");
    }

    /// Off MUSL the row names the platform allocator; on MUSL, jemalloc.
    #[test]
    fn detail_names_this_builds_allocator() {
        let detail = doctor_check().detail;
        if cfg!(target_env = "musl") {
            assert!(detail.contains("jemalloc"), "{detail}");
        } else {
            assert_eq!(detail, t!("doctor.allocator_system"));
        }
    }

    /// The jemalloc detail shows both sizes, in the locale's number format.
    #[test]
    fn jemalloc_detail_formats_both_sizes() {
        let mib = 1024 * 1024;
        let en = jemalloc_detail(3 * mib, 8 * mib, "en");
        assert!(en.contains("3.0 MiB") && en.contains("8.0 MiB"), "{en}");
        let de = jemalloc_detail(3 * mib, 8 * mib, "de");
        assert!(de.contains("3,0 MiB") && de.contains("8,0 MiB"), "{de}");
    }
}
