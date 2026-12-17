//! Fuzz the Org agenda layout (T1012): `vix_org::agenda_view_mapped` over
//! whatever a file holds, from a start day and span the first bytes choose.
//! It never panics; the map has one entry per output line; every mapped
//! line points at a headline of the file.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let (head, body) = data.split_at(data.len().min(3));
    let Ok(text) = std::str::from_utf8(body) else {
        return;
    };
    let pick = |i: usize| head.get(i).copied().map_or(0, i64::from);
    let start = (2026, 1 + pick(0) % 12, 1 + pick(1) % 28);
    let days = 1 + usize::from(head.get(2).copied().unwrap_or(0) % 40);
    let files = [("case.org".to_string(), text.to_string())];
    let (out, map) = vix_org::agenda_view_mapped(&files, start, days, (2026, 6, 15), 80, 14);
    assert_eq!(out.lines().count(), map.len(), "one map entry per line");
    let lines: Vec<&str> = text.split('\n').collect();
    for (file, line) in map.into_iter().flatten() {
        assert_eq!(file, 0);
        assert!(
            lines
                .get(line)
                .is_some_and(|l| vix_org::headline_level(l).is_some()),
            "line {line} is a headline"
        );
    }
    assert!(out.lines().count() > days, "a header and a line per day");
});
