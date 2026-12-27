//! Pasting into a buffer with the pasted block re-indented to where it lands,
//! and its line breaks written the way the buffer's are (T1123).

use super::{Code, add_or, sub_or};

impl Code {
    /// Paste text with **indentation awareness**.
    ///
    /// 1. Determine the indentation level at the cursor (`base_level`).
    /// 2. The first line of the pasted block is inserted at the cursor level (trimmed).
    /// 3. Subsequent lines adjust their indentation **relative to the previous non-empty line in the pasted block**:
    ///    - Compute `diff` = change in indentation from the previous non-empty line in the source block (clamped ±1).
    ///    - Apply `diff` to `prev_nonempty_level` to calculate the new insertion level.
    /// 4. Empty lines are inserted as-is and do not affect subsequent indentation.
    ///
    /// This ensures that pasted blocks keep their relative structure while aligning to the cursor.
    ///
    /// Inserts `text` with indentation-awareness at `offset`. Returns the number of characters inserted.
    pub fn smart_paste(&mut self, offset: usize, text: &str) -> usize {
        let (row, col) = self.point(offset);
        let base_level = self.indentation_level(row, col);
        let indent_unit = self.indent();

        if indent_unit.is_empty() {
            let text = self.with_line_ending(text);
            self.insert(offset, &text);
            return text.chars().count();
        }

        let lines: Vec<&str> = text.lines().collect();

        // Compute indentation levels of all lines in the source block
        let mut line_levels = Vec::with_capacity(lines.len());
        for line in &lines {
            let mut lvl = 0;
            let mut rest = *line;
            while let Some(after) = rest.strip_prefix(indent_unit.as_str()) {
                lvl = add_or(lvl, 1, usize::MAX);
                rest = after;
            }
            line_levels.push(lvl);
        }

        let mut result = Vec::with_capacity(lines.len());

        let (Some(first_line), Some(&first_level)) = (lines.first(), line_levels.first()) else {
            return 0;
        };
        result.push(first_line.trim_start().to_string());

        let mut prev_nonempty_level = base_level;
        let mut prev_line_level_in_block = first_level;

        for (&line, &cur) in lines.iter().zip(line_levels.iter()).skip(1) {
            if line.trim().is_empty() {
                result.push(line.to_string());
                continue;
            }

            // diff relative to previous non-empty line in the source block,
            // clamped to a single step in either direction.
            let new_level = match cur.cmp(&prev_line_level_in_block) {
                std::cmp::Ordering::Greater => add_or(prev_nonempty_level, 1, usize::MAX),
                std::cmp::Ordering::Less => sub_or(prev_nonempty_level, 1, 0),
                std::cmp::Ordering::Equal => prev_nonempty_level,
            };
            let indents = indent_unit.repeat(new_level);
            let result_line = format!("{}{}", indents, line.trim_start());
            result.push(result_line);

            // update levels only for non-empty line
            prev_nonempty_level = new_level;
            prev_line_level_in_block = cur;
        }

        // `lines()` drops the block's trailing newline; put it back, so pasting a
        // whole line stays a whole line instead of running into the next paste.
        let mut to_insert = result.join("\n");
        if text.ends_with('\n') {
            to_insert.push('\n');
        }
        // `lines()` took the ends off, so say which the paste had.
        if text.contains("\r\n") {
            to_insert = to_insert.replace('\n', "\r\n");
        }
        let to_insert = self.with_line_ending(&to_insert);
        self.insert(offset, &to_insert);
        to_insert.chars().count()
    }
}
