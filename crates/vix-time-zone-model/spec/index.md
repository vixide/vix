# Time Zone

Time-zone modeling: the IANA canonical zone table + the app-wide active zone.
Vix has one application-wide **active time zone**, used by features that show
times (e.g. the clock box). It is chosen from a filterable list of IANA zones and
persisted across sessions.

## Choosing a zone

**View → Time Zone** is a submenu listing every IANA zone, each labeled
`UTC±HH:MM  Name` and ordered by **UTC offset** then name. Selecting one sets the
active zone; the item dispatches `view.time_zone:<name>`.

The chosen zone's canonical name is saved in `settings.time_zone` (default
`"UTC"`) and re-applied at startup.

## Data and offsets

The model is the full IANA **canonical** zone list (one entry per name from the
system tz database `zone.tab`), each carrying its **standard** (non-DST) UTC
offset, a DST flag, and the standard-period abbreviation, computed by
`scripts/time-zones [YYYY-MM-DD]` from the system tz database (Python
`zoneinfo`) for the twelve months from that date (default today): the lowest
offset in that year is the standard one, the zone has DST when its offset
changes within it, and the abbreviation is the one it has at that offset. The
script keeps the zone names and rewrites only those fields, so its diff shows
what the tz database changed. Run it when the system tz database is updated.

Refreshed on 2026-12-18 with tzdata 2026f: America/Vancouver, America/Edmonton,
America/Inuvik and America/Winnipeg keep daylight time all year from
2026-11-01 (UTC−07:00 MST, UTC−06:00 CST, UTC−06:00 CST, UTC−05:00 EST), and
Africa/Casablanca and Africa/El_Aaiun are on UTC+00:00 from 2026-09-20. A test
pins those zones, checks every offset is a whole quarter hour within
UTC±14:00, and that no zone in the Americas is east of Greenwich.

Offsets are standard time and do **not** shift with daylight saving — the model
is pure data with no tz-rule engine. DST-accurate offsets would require the
binary tz database at runtime and are out of scope. Times shown elsewhere (the
clock box) therefore use the standard offset.

## As implemented in Vix

`time_zone_model` owns the zone table (`ZONES`, `Zone`), offset formatting
(`format_offset`, `Zone::offset_label`), and the active-zone state (`set_active`,
`active`, `active_name`, `active_offset_minutes`), mirroring the theme model. The
host builds the View → Time Zone submenu from `ZONES` (sorted by offset then
name) and applies a chosen zone by name (`set_time_zone_by_name`), persisting it.
See `crates/vix-time-zone-model/spec/index.md`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Offsets are split with `unsigned_abs` (`i32::MIN` minutes used to overflow in `abs`); the divisions by the constant 60 carry `RCA-EXC-2` expectations. The active-zone lookup indexes the table under an `RCA-EXC-2` expectation instead of falling back to UTC: the stored index only comes from `set_active`, which stores `index_of` results, and the table is a non-empty constant. No fallbacks are declared.
