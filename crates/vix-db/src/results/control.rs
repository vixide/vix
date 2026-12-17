//! The results grid under the pointer and the context menu
//! (`vix_data_grid::GridControl`, T1032 to T1034). It sorts by several
//! columns as the Table Editor does (`results::sort`); deleting rows stages
//! their deletion (T777), only in an editable table preview; copying as SQL
//! `INSERT`s quotes for the connection.

use vix_data_grid::{GridAction, GridControl, RowId, Surface, View};

use super::keys::ids_of;
use crate::Browser;
use crate::catalog::{quote_ident, quote_value, table_target};
use crate::connect::Kind;

impl Browser {
    /// The arrival indices of the rows the context menu acts on: the
    /// selected ones in the order shown (hidden ones after), or the cursor's.
    fn picked_indices(&self) -> Vec<usize> {
        let shown = self.shown_rows();
        let selection = self.grid_view.selection();
        if selection.is_empty() {
            return shown.get(self.grid.sel).copied().into_iter().collect();
        }
        let hidden = (0..self.grid.rows.len()).filter(|r| !shown.contains(r));
        shown
            .iter()
            .copied()
            .chain(hidden)
            .filter(|r| RowId::try_from(*r).is_ok_and(|id| selection.contains(id)))
            .collect()
    }
}

impl Browser {
    /// The statement behind the results grid, which names it for the
    /// column widths kept across a reload of the same query (T1034).
    #[must_use]
    pub fn results_statement(&self) -> Option<&str> {
        self.grid_source.as_ref().map(|(sql, _)| sql.as_str())
    }

    /// The table the results grid previews, when it shows one (`p` on a
    /// table), which names an export of its rows (T1052).
    #[must_use]
    pub fn results_table(&self) -> Option<&str> {
        let (_, table) = self.grid_source.as_ref()?;
        table.as_ref().map(|(_, name)| name.as_str())
    }
}

impl GridControl for Browser {
    fn surface(&self) -> Surface {
        Surface::Results
    }

    fn view(&self) -> &View {
        &self.grid_view
    }

    fn view_mut(&mut self) -> &mut View {
        &mut self.grid_view
    }

    fn shown_ids(&self) -> Vec<RowId> {
        ids_of(&self.shown_rows())
    }

    fn cursor_row(&self) -> Option<usize> {
        (self.grid.sel < self.shown_rows().len()).then_some(self.grid.sel)
    }

    fn set_cursor_row(&mut self, row: usize) {
        self.grid.sel = row;
    }

    fn selectable(&self) -> bool {
        true
    }

    fn sort_by(&mut self, col: usize, add: bool) -> Option<String> {
        self.sort_results(col, add);
        None
    }

    fn headers(&self) -> Vec<String> {
        self.grid.headers.clone()
    }

    fn action_rows(&self) -> Vec<Vec<String>> {
        self.picked_indices()
            .into_iter()
            .filter_map(|r| self.grid.rows.get(r).cloned())
            .collect()
    }

    /// Stage the deletion of each row (T777): a staged new row is dropped,
    /// a row already staged for deletion stays so.
    fn delete_rows(&mut self) -> Option<String> {
        let mut picked = self.picked_indices();
        picked.sort_unstable();
        let mut count = 0usize;
        for &row in picked.iter().rev() {
            if self.staged.is_inserted(row) {
                self.discard_new_row(row);
            } else if self.staged.row_kind(&self.edits, row)
                != Some(crate::staging::ChangeKind::Deleted)
            {
                self.staged.toggle_delete(row);
            }
            count = count.checked_add(1).unwrap_or(count);
        }
        self.grid_view.selection_mut().clear();
        Some(t!("status.grid_rows_delete_staged", count = count).to_string())
    }

    fn sql_insert(&self, rows: &[Vec<String>]) -> Option<String> {
        let kind = self.conn.as_ref().map_or(Kind::Postgres, |c| c.kind);
        let target = match &self.edit_table {
            Some((schema, table)) => table_target(kind, schema, table),
            None => quote_ident(kind, "result"),
        };
        let cols: Vec<String> = self
            .grid
            .headers
            .iter()
            .map(|h| quote_ident(kind, h))
            .collect();
        let lines: Vec<String> = rows
            .iter()
            .map(|row| {
                let values: Vec<String> = (0..cols.len())
                    .map(|c| match row.get(c).map(String::as_str) {
                        None | Some("") => "NULL".to_string(),
                        Some(v) => quote_value(kind, v),
                    })
                    .collect();
                format!(
                    "INSERT INTO {target} ({}) VALUES ({});",
                    cols.join(", "),
                    values.join(", ")
                )
            })
            .collect();
        Some(lines.join("\n"))
    }

    fn refuse(&self, action: GridAction) -> Option<&'static str> {
        (action == GridAction::DeleteRows && !self.editable()).then_some("ui.grid_reason_read_only")
    }
}

#[cfg(test)]
mod tests {
    use vix_data_grid::{ActionOutcome, GridAction, GridControl, refusal, run};

    use crate::Pane;
    use crate::test_support::{family, preview, workbench};

    #[test]
    fn a_previewed_table_names_the_results_and_a_query_does_not() {
        let mut b = family(false);
        assert_eq!(b.results_table(), None);
        preview(&mut b, "parent");
        assert_eq!(b.results_table(), Some("parent"));
    }

    #[test]
    fn copies_as_inserts_sorts_by_several_keys_and_refuses_a_read_only_delete() {
        let mut b = workbench(false, &[]);
        b.focus = Pane::Results;
        b.set_results(
            vec!["id".into(), "name".into()],
            vec![
                vec!["1".into(), "O'Hara".into()],
                vec!["2".into(), String::new()],
            ],
        );
        run(&mut b, GridAction::SelectAll).unwrap();
        let Ok(ActionOutcome::Copy(sql, _)) = run(&mut b, GridAction::CopySqlInsert) else {
            panic!("copies");
        };
        assert_eq!(
            sql,
            "INSERT INTO \"result\" (\"id\", \"name\") VALUES (1, 'O''Hara');\n\
             INSERT INTO \"result\" (\"id\", \"name\") VALUES (2, NULL);"
        );
        assert_eq!(
            refusal(&b, GridAction::DeleteRows),
            Some("ui.grid_reason_read_only")
        );
        assert_eq!(
            refusal(&b, GridAction::DuplicateRows),
            Some("ui.grid_reason_table_editor_only")
        );
        assert_eq!(b.sort_by(0, false), None);
        assert_eq!(b.sort_by(1, true), None, "a second key");
        assert_eq!(b.sort_by(0, true), None, "the first key cycles");
        assert_eq!(b.grid.sort, Some((0, false)));
        assert_eq!(b.results_sort_keys().len(), 2);
    }
}
