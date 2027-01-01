//! The summary of the selected rows' cells in the cursor's column (T1180):
//! how many hold something, how many are empty, and the sum, average,
//! minimum and maximum of those that are numbers.
//!
//! A cell is a number exactly when [`crate::compare_cells`] sorts it as one:
//! it parses, trimmed, as a finite `f64`. Integers and plain decimals are
//! added and compared exactly (in `i128`), so `0.1` and `0.2` make `0.3`
//! and a `bigint` keeps its last digit. Anything else (an exponent, more
//! digits than `i128` holds, a sum past its range) is worked in `f64` and
//! shown with [`APPROXIMATE`].

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::Selection;

/// The mark before a value that is rounded.
const APPROXIMATE: char = '\u{2248}';

/// The most decimal places an average adds to those of its cells.
const AVERAGE_PLACES: u32 = 6;

/// The longest minimum or maximum shown as the cell has it.
const LONGEST_CELL: usize = 32;

/// The summary of some cells, its values already worded as numbers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Summary {
    /// Cells that are not empty.
    pub count: usize,
    /// Cells that are empty or only spaces (a database `NULL` is drawn, and
    /// so counted, as empty).
    pub empty: usize,
    /// Cells that are numbers; the values below are of these only.
    pub numbers: usize,
    /// Their sum; `None` with no number, or past what `f64` holds.
    pub sum: Option<String>,
    /// Their mean; `None` with no number.
    pub average: Option<String>,
    /// The smallest, as its cell has it.
    pub minimum: Option<String>,
    /// The largest, as its cell has it.
    pub maximum: Option<String>,
}

impl Summary {
    /// The summary in the interface's language, for a status line or title:
    /// the values first, then the counts. `numbers` is said only when some
    /// of the cells counted are not numbers, `empty` only when some are.
    #[must_use]
    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        if self.numbers > 0 {
            parts.push(match &self.sum {
                Some(value) => t!("status.grid_summary_sum", value = value).to_string(),
                None => t!("status.grid_summary_sum_too_large").to_string(),
            });
        }
        if let Some(value) = &self.average {
            parts.push(t!("status.grid_summary_average", value = value).to_string());
        }
        if let Some(value) = &self.minimum {
            parts.push(t!("status.grid_summary_minimum", value = value).to_string());
        }
        if let Some(value) = &self.maximum {
            parts.push(t!("status.grid_summary_maximum", value = value).to_string());
        }
        parts.push(t!("status.grid_summary_count", n = self.count).to_string());
        if self.numbers > 0 && self.numbers < self.count {
            parts.push(t!("status.grid_summary_numbers", n = self.numbers).to_string());
        }
        if self.empty > 0 {
            parts.push(t!("status.grid_summary_empty", n = self.empty).to_string());
        }
        parts.join("  ")
    }
}

/// An exact decimal: `units` times ten to the `-places`.
#[derive(Debug, Clone, Copy)]
struct Decimal {
    /// The digits as a whole number, signed.
    units: i128,
    /// How many of them come after the point.
    places: u32,
}

impl Decimal {
    /// Zero.
    const ZERO: Decimal = Decimal {
        units: 0,
        places: 0,
    };

    /// `text` as a plain decimal (a sign, digits, at most one point) that
    /// `i128` holds.
    fn parse(text: &str) -> Option<Decimal> {
        let (negative, digits) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text.strip_prefix('+').unwrap_or(text)),
        };
        let (mut units, mut places, mut point, mut any) = (0i128, 0u32, false, false);
        for c in digits.chars() {
            if c == '.' && !point {
                point = true;
                continue;
            }
            let digit = i128::from(c.to_digit(10)?);
            units = units.checked_mul(10)?.checked_add(digit)?;
            any = true;
            if point {
                places = places.checked_add(1)?;
            }
        }
        if !any {
            return None;
        }
        if negative {
            units = units.checked_neg()?;
        }
        Some(Decimal { units, places })
    }

    /// The units of `self` written with `places` places (not fewer than its
    /// own).
    fn units_at(self, places: u32) -> Option<i128> {
        let more = places.checked_sub(self.places)?;
        self.units.checked_mul(10i128.checked_pow(more)?)
    }

    /// `self + other`, when it fits.
    fn add(self, other: Decimal) -> Option<Decimal> {
        let places = self.places.max(other.places);
        let units = self
            .units_at(places)?
            .checked_add(other.units_at(places)?)?;
        Some(Decimal { units, places })
    }

    /// How `self` and `other` compare, when both fit the same places.
    fn compare(self, other: Decimal) -> Option<Ordering> {
        let places = self.places.max(other.places);
        Some(self.units_at(places)?.cmp(&other.units_at(places)?))
    }

    /// The number written out, without trailing zeros after the point.
    fn written(self) -> String {
        let digits = self.units.unsigned_abs().to_string();
        let places = usize::try_from(self.places).unwrap_or(usize::MAX);
        let padded = format!(
            "{digits:0>width$}",
            width = crate::add_or(places, 1, places)
        );
        let at = crate::sub_or(padded.len(), places, 0);
        let (whole, fraction) = padded.split_at_checked(at).unwrap_or((&padded, ""));
        let fraction = fraction.trim_end_matches('0');
        let sign = if self.units < 0 { "-" } else { "" };
        if fraction.is_empty() {
            format!("{sign}{whole}")
        } else {
            format!("{sign}{whole}.{fraction}")
        }
    }

    /// The mean of `n` numbers whose sum is `self`, rounded (half away from
    /// zero) to [`AVERAGE_PLACES`] more places where they fit, and marked
    /// when rounding lost something.
    fn divided_by(self, n: usize) -> Option<String> {
        let n = i128::try_from(n).ok()?;
        let (scaled, places) = (0..=AVERAGE_PLACES).rev().find_map(|more| {
            let places = self.places.checked_add(more)?;
            Some((self.units_at(places)?, places))
        })?;
        let mut units = scaled.checked_div(n)?;
        let rest = scaled.checked_rem(n)?;
        if rest.unsigned_abs().checked_mul(2)? >= n.unsigned_abs() {
            units = units.checked_add(scaled.signum())?;
        }
        let written = Decimal { units, places }.written();
        Some(if rest == 0 {
            written
        } else {
            format!("{APPROXIMATE}{written}")
        })
    }
}

/// `x`, rounded for reading: six places, or a power of ten when very large or
/// very small.
fn rounded(x: f64) -> String {
    let size = x.abs();
    let trim = |s: &str| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    if size > 0.0 && !(1e-6..1e15).contains(&size) {
        let written = format!("{x:.6e}");
        match written.split_once('e') {
            Some((digits, power)) => format!("{}e{power}", trim(digits)),
            None => written,
        }
    } else {
        trim(&format!("{x:.6}"))
    }
}

/// The smallest or largest number met so far.
#[derive(Debug, Clone)]
struct Extreme {
    /// Its value, as near as `f64` gets.
    near: f64,
    /// Its exact value, when it is a plain decimal.
    exact: Option<Decimal>,
    /// The cell, trimmed.
    text: String,
}

impl Extreme {
    /// How a number compares with this one: exactly when both can be.
    fn order_of(&self, near: f64, exact: Option<Decimal>) -> Ordering {
        exact
            .zip(self.exact)
            .and_then(|(a, b)| a.compare(b))
            .unwrap_or_else(|| near.total_cmp(&self.near))
    }

    /// What to show for it.
    fn shown(self) -> String {
        if self.text.len() <= LONGEST_CELL {
            self.text
        } else {
            format!("{APPROXIMATE}{}", rounded(self.near))
        }
    }
}

/// Cells added one at a time, made into a [`Summary`] by
/// [`Tally::finish`].
#[derive(Debug, Clone)]
pub struct Tally {
    /// Cells that hold something.
    count: usize,
    /// Empty cells.
    empty: usize,
    /// Cells that are numbers.
    numbers: usize,
    /// The exact sum, while every number so far is exact and it fits.
    exact: Option<Decimal>,
    /// The sum in `f64`.
    sum: f64,
    /// The running mean in `f64`, which cannot overflow as the sum can.
    mean: f64,
    /// `numbers` as an `f64`, for the running mean.
    weight: f64,
    /// The smallest number.
    minimum: Option<Extreme>,
    /// The largest number.
    maximum: Option<Extreme>,
}

impl Default for Tally {
    fn default() -> Self {
        Tally {
            count: 0,
            empty: 0,
            numbers: 0,
            exact: Some(Decimal::ZERO),
            sum: 0.0,
            mean: 0.0,
            weight: 0.0,
            minimum: None,
            maximum: None,
        }
    }
}

impl Tally {
    /// Count one cell.
    pub fn add(&mut self, cell: &str) {
        let text = cell.trim();
        if text.is_empty() {
            self.empty = crate::add_or(self.empty, 1, self.empty);
            return;
        }
        self.count = crate::add_or(self.count, 1, self.count);
        let Some(near) = text.parse::<f64>().ok().filter(|n| n.is_finite()) else {
            return;
        };
        self.numbers = crate::add_or(self.numbers, 1, self.numbers);
        let exact = Decimal::parse(text);
        self.exact = self.exact.zip(exact).and_then(|(sum, x)| sum.add(x));
        self.sum += near;
        let before = self.weight;
        self.weight += 1.0;
        self.mean = self.mean * (before / self.weight) + near / self.weight;
        let extreme = || Extreme {
            near,
            exact,
            text: text.to_string(),
        };
        if self
            .minimum
            .as_ref()
            .is_none_or(|m| m.order_of(near, exact) == Ordering::Less)
        {
            self.minimum = Some(extreme());
        }
        if self
            .maximum
            .as_ref()
            .is_none_or(|m| m.order_of(near, exact) == Ordering::Greater)
        {
            self.maximum = Some(extreme());
        }
    }

    /// The summary of every cell added.
    #[must_use]
    pub fn finish(self) -> Summary {
        let some = self.numbers > 0;
        let exact = self.exact.filter(|_| some);
        let sum = match exact {
            Some(sum) => Some(sum.written()),
            None => (some && self.sum.is_finite())
                .then(|| format!("{APPROXIMATE}{}", rounded(self.sum))),
        };
        let average = exact
            .and_then(|sum| sum.divided_by(self.numbers))
            .or_else(|| some.then(|| format!("{APPROXIMATE}{}", rounded(self.mean))));
        Summary {
            count: self.count,
            empty: self.empty,
            numbers: self.numbers,
            sum,
            average,
            minimum: self.minimum.map(Extreme::shown),
            maximum: self.maximum.map(Extreme::shown),
        }
    }
}

/// The summaries worked out for one revision of the cells and one state of
/// the selection, by column, so that a frame reads no cell twice.
#[derive(Debug, Clone, Default)]
pub(crate) struct Cache {
    /// The grid's revision and the selection's stamp the entries belong to.
    of: Option<(u64, u64)>,
    /// The summary of each column asked for.
    columns: BTreeMap<usize, Summary>,
}

impl Cache {
    /// The summary of column `col`, read with `read` only when it is not
    /// kept; `None` with nothing selected.
    pub(crate) fn summary(
        &mut self,
        selection: &Selection,
        revision: u64,
        col: usize,
        read: impl FnOnce(&Selection, &mut Tally),
    ) -> Option<&Summary> {
        if selection.is_empty() {
            self.of = None;
            self.columns.clear();
            return None;
        }
        let of = (revision, selection.stamp());
        if self.of != Some(of) {
            self.of = Some(of);
            self.columns.clear();
        }
        Some(self.columns.entry(col).or_insert_with(|| {
            let mut tally = Tally::default();
            read(selection, &mut tally);
            tally.finish()
        }))
    }
}

#[cfg(test)]
mod tests;
