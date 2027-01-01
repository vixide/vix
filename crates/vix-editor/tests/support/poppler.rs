//! Poppler, which the PDF tests render and read with (T1148).

use vix_editor::pdf::Poppler;

/// Poppler's tools, or `None` on a machine without them. The CI jobs that
/// install `poppler-utils` set `VIX_REQUIRE_POPPLER`, so there a test cannot
/// pass without running.
pub(crate) fn poppler() -> Option<Poppler> {
    let tools = Poppler::find_on_path();
    assert!(
        tools.is_some() || std::env::var_os("VIX_REQUIRE_POPPLER").is_none(),
        "VIX_REQUIRE_POPPLER is set and Poppler is not installed"
    );
    if tools.is_none() {
        eprintln!("Poppler is not installed: the tool runs are left out");
    }
    tools
}
