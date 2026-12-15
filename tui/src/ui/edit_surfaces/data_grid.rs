//! The thin TUI side of the shared grid (`vix-data-grid`, T1029): the host
//! styles, and a scrollbar beside the rows showing where the view is in the
//! whole row count.

use ratatui::prelude::*;
use vix_data_grid::{Highlight, Look};

use crate::geo::Geo;
use crate::theme;
use crate::ui::draw_scrollbar;

/// The theme's grid styles: base cells, `header` for the header row, and
/// the selection in reversed video.
pub(in crate::ui) fn look(highlight: Highlight, header: Style) -> Look {
    Look {
        base: theme::base(),
        header,
        selected: theme::selected(),
        highlight,
    }
}

/// Draw a grid of `rows` data rows into `area` (its header on the first
/// line): `render` draws the grid into the rect it is given and returns its
/// first visible row. When the rows overflow the body, the last column of
/// the body holds a scrollbar placed by that row in the whole row count.
pub(in crate::ui) fn draw_grid(
    frame: &mut Frame,
    area: Rect,
    rows: usize,
    render: impl FnOnce(&mut Buffer, Rect) -> usize,
) {
    let body = usize::from(area.height.minus(1));
    let overflow = rows > body && area.width > 1;
    let grid_area = if overflow {
        Rect {
            width: area.width.minus(1),
            ..area
        }
    } else {
        area
    };
    let first = render(frame.buffer_mut(), grid_area);
    if overflow {
        let bar = Rect {
            x: area.right().minus(1),
            y: area.y.plus(1),
            width: 1,
            height: area.height.minus(1),
        };
        draw_scrollbar(frame, bar, first, rows.minus(body));
    }
}

/// Render-test helpers shared by the three grids' tests (T1028).
#[cfg(test)]
pub(crate) mod test_support {
    use ratatui::buffer::Buffer;
    use vix_data_grid::display_width;

    /// Each line of `buf` as it is shown: the blank cell a wide character
    /// covers is skipped, so display columns can be measured on the text.
    pub(crate) fn shown(buf: &Buffer) -> Vec<String> {
        (0..buf.area.height)
            .map(|y| {
                let mut line = String::new();
                let mut x = 0u16;
                while x < buf.area.width {
                    let symbol = buf[(x, y)].symbol();
                    line.push_str(symbol);
                    x += u16::try_from(display_width(symbol).max(1)).unwrap();
                }
                line
            })
            .collect()
    }

    /// The display column at which each needle first appears on a line of
    /// its own, searching from the top.
    pub(crate) fn columns_of(lines: &[String], needles: &[&str]) -> Vec<Option<usize>> {
        needles
            .iter()
            .map(|n| {
                lines
                    .iter()
                    .find_map(|l| l.find(n).map(|i| display_width(&l[..i])))
            })
            .collect()
    }

    /// Assert every needle starts at the same display column.
    pub(crate) fn assert_aligned(lines: &[String], needles: &[&str]) {
        let at = columns_of(lines, needles);
        assert!(
            at.iter().all(|c| c.is_some() && *c == at[0]),
            "not aligned: {at:?} in {lines:#?}"
        );
    }
}
