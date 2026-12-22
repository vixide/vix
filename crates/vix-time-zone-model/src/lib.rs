//! Time-zone modeling for Vix.
//!
//! This crate owns two things:
//!
//! - [`ZONES`]: the full IANA *canonical* zone table — one [`Zone`] per name from
//!   the system tz database, carrying its **standard** (non-DST) UTC offset, a
//!   DST flag, and the standard-period abbreviation. The data is generated (see
//!   `src/zones.rs` and `spec/index.md`); offsets are standard time, so they do
//!   not shift with daylight saving.
//! - The single application-wide **active time zone**, mirroring how the theme
//!   model holds the one active theme. UI crates (the time-zone chooser) set it;
//!   readers (the clock panel, status bar) query it. It defaults to UTC.
//!
//! The crate is pure data with no dependencies and no I/O.
//!
//! [`ZONES`] is sorted by name and every [`ZONES`] lookup is a linear scan; at
//! 419 entries that is cheaper than maintaining an index. The active zone is
//! stored as an *index* into the table (not a name) so reads are `Copy`-cheap
//! and cannot dangle. Spec: `crates/vix-time-zone-model/spec/index.md`.
//!
//! # Examples
//! ```
//! assert_eq!(vix_time_zone_model::format_offset(-300), "UTC-05:00");
//! assert!(vix_time_zone_model::index_of("Europe/Paris").is_some());
//! ```

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

mod zones;
pub use zones::ZONES;

/// One IANA canonical time zone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Zone {
    /// Canonical IANA name, e.g. `"America/New_York"`.
    pub name: &'static str,
    /// Standard (non-DST) offset from UTC, in minutes (e.g. `-300` for UTC−05:00).
    pub std_offset_minutes: i32,
    /// Whether the zone observes daylight saving at some point in the year.
    pub has_dst: bool,
    /// Abbreviation during the standard period, e.g. `"EST"` (may be empty or a
    /// numeric form like `"+05"` for zones the database does not name).
    pub abbrev: &'static str,
}

impl Zone {
    /// The offset formatted as `UTC±HH:MM` (standard time).
    #[must_use]
    pub fn offset_label(&self) -> String {
        format_offset(self.std_offset_minutes)
    }
}

/// Format an offset in minutes as `UTC±HH:MM`.
#[must_use]
pub fn format_offset(minutes: i32) -> String {
    let sign = if minutes < 0 { '-' } else { '+' };
    // Sign is printed separately so a negative sub-hour offset (e.g. -00:30)
    // keeps its minus sign, which `minutes / 60` alone would lose.
    // `unsigned_abs` has no overflow at `i32::MIN`, unlike `abs`.
    let m = minutes.unsigned_abs();
    #[expect(
        clippy::integer_division,
        reason = "RCA-EXC-2: the divisor is the constant 60"
    )]
    let (hours, rest) = (m / 60, m % 60);
    format!("UTC{sign}{hours:02}:{rest:02}")
}

/// Index of `name` in [`ZONES`] (exact match), if present.
#[must_use]
pub fn index_of(name: &str) -> Option<usize> {
    ZONES.iter().position(|z| z.name == name)
}

/// The index of the UTC zone, used as the default active zone.
#[must_use]
pub fn utc_index() -> usize {
    index_of("UTC").unwrap_or(0)
}

/// The active zone: an index into `ZONES`. `None` means "not yet set" and reads
/// as UTC. A `RwLock` (not an atomic) to mirror `vix-theme-model`'s identical
/// pattern; accessed only through `read`/`write` so poisoning is recovered.
static ACTIVE: RwLock<Option<usize>> = RwLock::new(None);

/// Read-lock [`ACTIVE`], recovering from poisoning instead of panicking (Run
/// H, T534) — same rationale and pattern as `vix-theme-model`'s identical
/// helper: a panic anywhere else while holding this lock would otherwise
/// permanently poison this process-wide static, and the guarded value can
/// never itself be left inconsistent by a panicking writer (the one write
/// here is a single plain assignment, see [`set_active`]), so recovering it
/// is safe, not just convenient.
fn read() -> RwLockReadGuard<'static, Option<usize>> {
    ACTIVE
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Write-lock [`ACTIVE`]; see [`read`] for why poisoning is recovered from
/// rather than panicked on.
fn write() -> RwLockWriteGuard<'static, Option<usize>> {
    ACTIVE
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Set the active zone by canonical `name`. Returns `true` if the name is known
/// (and was applied); `false` leaves the active zone unchanged.
#[must_use]
pub fn set_active(name: &str) -> bool {
    match index_of(name) {
        Some(i) => {
            *write() = Some(i);
            true
        }
        None => false,
    }
}

/// The active [`Zone`] (UTC until one is set).
#[must_use]
pub fn active() -> &'static Zone {
    let idx = read().unwrap_or_else(utc_index);
    #[expect(
        clippy::indexing_slicing,
        reason = "RCA-EXC-2: the stored index only comes from `set_active`, which stores `index_of` results, and `utc_index` is an `index_of` result or 0; ZONES is a constant, non-empty table"
    )]
    let zone = &ZONES[idx];
    zone
}

/// The active zone's canonical name.
#[must_use]
pub fn active_name() -> &'static str {
    active().name
}

/// The active zone's standard UTC offset, in minutes.
#[must_use]
pub fn active_offset_minutes() -> i32 {
    active().std_offset_minutes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every offset is a whole quarter hour within UTC±14:00, each zone has an
    /// abbreviation, no zone in the Americas is east of Greenwich, and the four Canadian
    /// zones on permanent daylight time (tzdata 2026f, from 2026-11-01) have
    /// their new offsets.
    #[test]
    fn zone_data_is_sane_and_current() {
        for z in ZONES {
            assert!(z.std_offset_minutes.abs() <= 14 * 60, "{}", z.name);
            assert_eq!(z.std_offset_minutes % 15, 0, "{}", z.name);
            assert!(!z.abbrev.is_empty(), "{}", z.name);
            if z.name.starts_with("America/") {
                assert!(z.std_offset_minutes <= 0, "{}", z.name); // Danmarkshavn is UTC
            }
        }
        let zone = |n: &str| &ZONES[index_of(n).unwrap()];
        for (name, minutes, abbrev) in [
            ("America/Vancouver", -420, "MST"),
            ("America/Edmonton", -360, "CST"),
            ("America/Inuvik", -360, "CST"),
            ("America/Winnipeg", -300, "EST"),
            ("Africa/Casablanca", 0, "+00"),
            ("America/New_York", -300, "EST"),
            ("Asia/Kolkata", 330, "IST"),
            ("Asia/Kathmandu", 345, "+0545"),
        ] {
            let z = zone(name);
            assert_eq!(
                (z.std_offset_minutes, z.abbrev),
                (minutes, abbrev),
                "{name}"
            );
        }
        assert!(!zone("America/Vancouver").has_dst && zone("America/New_York").has_dst);
    }

    /// The UTC zone's index and a zone's label. (The active zone is global:
    /// only `active_defaults_to_utc_then_follows_set` touches it.)
    #[test]
    fn utc_index_and_offset_labels() {
        assert_eq!(ZONES[utc_index()].name, "UTC");
        assert_eq!(
            ZONES[index_of("Asia/Kolkata").unwrap()].offset_label(),
            "UTC+05:30"
        );
    }

    #[test]
    fn table_is_sorted_and_has_utc() {
        assert_ne!(ZONES, []);
        assert!(index_of("UTC").is_some());
        assert!(index_of("America/New_York").is_some());
        let sorted = ZONES.windows(2).all(|w| w[0].name <= w[1].name);
        assert!(sorted, "zones must be sorted by name");
    }

    #[test]
    fn offset_formatting() {
        assert_eq!(format_offset(0), "UTC+00:00");
        assert_eq!(format_offset(-300), "UTC-05:00");
        assert_eq!(format_offset(330), "UTC+05:30");
        assert_eq!(format_offset(840), "UTC+14:00");
    }

    #[test]
    fn active_defaults_to_utc_then_follows_set() {
        // Default (before any set on this lock) reads as UTC.
        assert_eq!(active().std_offset_minutes, 0);
        assert!(set_active("America/New_York"));
        assert_eq!(active_name(), "America/New_York");
        assert_eq!(active_offset_minutes(), -300);
        assert!(!set_active("Not/AZone"));
        assert_eq!(active_name(), "America/New_York");

        // T534 (Run H): a panic while another thread holds the lock must not
        // poison it for good — before the fix (a bare `.expect("time-zone
        // lock")`), every call below would itself panic once poisoned. Stays
        // in this same test (not a separate one), matching the sibling
        // `vix-theme-model` crate's convention of one test touching this
        // process-global static, to avoid interference from parallel test
        // threads in the same binary.
        let panicked = std::thread::spawn(|| {
            let _guard = ACTIVE.write().unwrap();
            panic!("simulated panic while holding the time-zone lock");
        })
        .join();
        assert!(panicked.is_err(), "the spawned thread did panic");
        let _ = active(); // would panic here before the fix

        // Restore for any other test ordering.
        assert!(set_active("UTC"));
    }

    #[test]
    fn format_offset_handles_the_extremes() {
        // `i32::MIN.abs()` overflows; `unsigned_abs` does not.
        assert_eq!(format_offset(i32::MIN), "UTC-35791394:08");
        assert_eq!(format_offset(i32::MAX), "UTC+35791394:07");
        assert_eq!(format_offset(-30), "UTC-00:30");
        assert_eq!(format_offset(0), "UTC+00:00");
    }

    /// A numeric abbreviation (`-03`, `+0530`) names the zone's offset, so
    /// the two agree, sign included.
    #[test]
    fn a_numeric_abbreviation_matches_its_offset() {
        let mut checked = 0;
        for z in ZONES {
            let Some(sign) = z.abbrev.chars().next().filter(|c| matches!(c, '+' | '-')) else {
                continue;
            };
            let digits = &z.abbrev[1..];
            let (hours, minutes) = digits.split_at(2.min(digits.len()));
            let hours: i32 = hours.parse().expect("hours");
            let minutes: i32 = if minutes.is_empty() {
                0
            } else {
                minutes.parse().expect("minutes")
            };
            let magnitude = hours * 60 + minutes;
            let expected = if sign == '-' { -magnitude } else { magnitude };
            assert_eq!(z.std_offset_minutes, expected, "{} ({})", z.name, z.abbrev);
            checked += 1;
        }
        assert!(checked > 50, "only {checked} numeric abbreviations");
    }

    /// Named abbreviations west of Greenwich carry their offsets too.
    #[test]
    fn named_western_abbreviations_have_their_offsets() {
        for (abbrev, offset) in [("AST", -240), ("HST", -600), ("SST", -660)] {
            let zones: Vec<_> = ZONES.iter().filter(|z| z.abbrev == abbrev).collect();
            assert!(!zones.is_empty(), "{abbrev}");
            for z in zones {
                assert_eq!(z.std_offset_minutes, offset, "{} ({abbrev})", z.name);
            }
        }
    }
}
