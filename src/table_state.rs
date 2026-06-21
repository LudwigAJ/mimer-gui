use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TableId {
    PortfolioPositions,
    EtfsFunds,
    Holdings,
    Documents,
    Dividends,
    ScheduledJobs,
    JobRuns,
    Alerts,
    ChartSeriesData,
    SearchResults,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDirection {
    Asc,
    Desc,
}

impl SortDirection {
    pub fn apply(self, ordering: Ordering) -> Ordering {
        match self {
            Self::Asc => ordering,
            Self::Desc => ordering.reverse(),
        }
    }

    pub fn marker(self) -> &'static str {
        match self {
            Self::Asc => "^",
            Self::Desc => "v",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortSpec {
    pub column: String,
    pub direction: SortDirection,
}

impl SortSpec {
    pub fn new(column: impl Into<String>, direction: SortDirection) -> Self {
        Self {
            column: column.into(),
            direction,
        }
    }

    pub fn is_column(&self, column: &str) -> bool {
        self.column == column
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableSelection {
    pub selected_index: Option<usize>,
}

impl TableSelection {
    pub fn clear(&mut self) {
        self.selected_index = None;
    }

    pub fn select(&mut self, index: usize) {
        self.selected_index = Some(index);
    }

    pub fn is_selected(&self, index: usize) -> bool {
        self.selected_index == Some(index)
    }

    pub fn move_by(&mut self, visible_indices: &[usize], offset: isize) -> Option<usize> {
        if visible_indices.is_empty() {
            self.clear();
            return None;
        }

        let last_position = visible_indices.len() - 1;
        let current_position = self
            .selected_index
            .and_then(|selected| visible_indices.iter().position(|index| *index == selected));

        let next_position = match (current_position, offset.cmp(&0)) {
            (Some(position), Ordering::Less) => position.saturating_sub(offset.unsigned_abs()),
            (Some(position), Ordering::Greater) => {
                position.saturating_add(offset as usize).min(last_position)
            }
            (Some(position), Ordering::Equal) => position,
            (None, Ordering::Less) => last_position,
            (None, Ordering::Equal | Ordering::Greater) => 0,
        };

        let selected = visible_indices[next_position];
        self.select(selected);
        Some(selected)
    }

    pub fn selected_visible<'a>(&self, visible_indices: &'a [usize]) -> Option<&'a usize> {
        let selected = self.selected_index?;
        visible_indices.iter().find(|index| **index == selected)
    }

    pub fn retain_visible(&mut self, visible_indices: &[usize]) {
        if self.selected_visible(visible_indices).is_none() {
            self.clear();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedCell {
    pub table_id: TableId,
    pub row_index: usize,
    pub column: String,
    pub display_value: String,
    pub raw_value: String,
}

impl SelectedCell {
    pub fn new(
        table_id: TableId,
        row_index: usize,
        column: impl Into<String>,
        display_value: impl Into<String>,
        raw_value: impl Into<String>,
    ) -> Self {
        Self {
            table_id,
            row_index,
            column: column.into(),
            display_value: display_value.into(),
            raw_value: raw_value.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditableCell {
    pub table_id: TableId,
    pub row_index: usize,
    pub column: String,
}

impl EditableCell {
    pub fn new(table_id: TableId, row_index: usize, column: impl Into<String>) -> Self {
        Self {
            table_id,
            row_index,
            column: column.into(),
        }
    }

    pub fn matches(&self, table_id: TableId, row_index: usize, column: &str) -> bool {
        self.table_id == table_id && self.row_index == row_index && self.column == column
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellEditState {
    pub editing_cell: Option<EditableCell>,
    pub draft: String,
}

impl CellEditState {
    pub fn begin(&mut self, cell: EditableCell, draft: impl Into<String>) {
        self.editing_cell = Some(cell);
        self.draft = draft.into();
    }

    pub fn cancel(&mut self) {
        self.editing_cell = None;
        self.draft.clear();
    }

    pub fn is_editing(&self) -> bool {
        self.editing_cell.is_some()
    }

    pub fn is_editing_cell(&self, table_id: TableId, row_index: usize, column: &str) -> bool {
        self.editing_cell
            .as_ref()
            .is_some_and(|cell| cell.matches(table_id, row_index, column))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableState {
    pub id: TableId,
    pub selection: TableSelection,
    pub selected_cell: Option<SelectedCell>,
    pub sort: Option<SortSpec>,
    pub filter: String,
    pub edit: CellEditState,
}

impl TableState {
    pub fn new(id: TableId) -> Self {
        Self {
            id,
            selection: TableSelection::default(),
            selected_cell: None,
            sort: None,
            filter: String::new(),
            edit: CellEditState::default(),
        }
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selection.selected_index
    }

    pub fn select(&mut self, index: usize) {
        self.selection.select(index);
        self.selected_cell = None;
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.selected_cell = None;
    }

    pub fn select_cell(
        &mut self,
        row_index: usize,
        column: impl Into<String>,
        display_value: impl Into<String>,
        raw_value: impl Into<String>,
    ) {
        self.selection.select(row_index);
        self.selected_cell = Some(SelectedCell::new(
            self.id,
            row_index,
            column,
            display_value,
            raw_value,
        ));
    }

    pub fn toggle_sort(&mut self, column: &str) -> Option<SortDirection> {
        let direction = match self
            .sort
            .as_ref()
            .filter(|sort| sort.is_column(column))
            .map(|sort| sort.direction)
        {
            Some(SortDirection::Asc) => Some(SortDirection::Desc),
            Some(SortDirection::Desc) => None,
            None => Some(SortDirection::Asc),
        };

        self.sort = direction.map(|direction| SortSpec::new(column, direction));
        direction
    }

    pub fn sort_direction(&self, column: &str) -> Option<SortDirection> {
        self.sort
            .as_ref()
            .filter(|sort| sort.is_column(column))
            .map(|sort| sort.direction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_selection_through_visible_indices() {
        let mut selection = TableSelection::default();
        let visible = [2, 4, 8];

        assert_eq!(selection.move_by(&visible, 1), Some(2));
        assert_eq!(selection.move_by(&visible, 1), Some(4));
        assert_eq!(selection.move_by(&visible, 1), Some(8));
        assert_eq!(selection.move_by(&visible, 1), Some(8));
        assert_eq!(selection.move_by(&visible, -1), Some(4));
    }

    #[test]
    fn clears_selection_when_there_are_no_visible_rows() {
        let mut selection = TableSelection {
            selected_index: Some(3),
        };

        assert_eq!(selection.move_by(&[], 1), None);
        assert_eq!(selection.selected_index, None);
    }

    #[test]
    fn toggles_sort_for_same_column_and_resets_for_new_column() {
        let mut table = TableState::new(TableId::PortfolioPositions);

        assert_eq!(table.toggle_sort("ticker"), Some(SortDirection::Asc));
        assert_eq!(table.toggle_sort("ticker"), Some(SortDirection::Desc));
        assert_eq!(table.toggle_sort("ticker"), None);
        assert_eq!(table.sort_direction("ticker"), None);
        assert_eq!(table.toggle_sort("market_value"), Some(SortDirection::Asc));
        assert_eq!(table.sort_direction("ticker"), None);
        assert_eq!(
            table.sort_direction("market_value"),
            Some(SortDirection::Asc)
        );
    }

    #[test]
    fn tracks_editable_cell_draft() {
        let mut edit = CellEditState::default();
        edit.begin(
            EditableCell::new(TableId::PortfolioPositions, 4, "price"),
            "12.30",
        );

        assert!(edit.is_editing());
        assert!(edit.is_editing_cell(TableId::PortfolioPositions, 4, "price"));
        edit.cancel();
        assert!(!edit.is_editing());
        assert!(edit.draft.is_empty());
    }

    #[test]
    fn tracks_selected_cell_payload() {
        let mut table = TableState::new(TableId::PortfolioPositions);
        table.select_cell(2, "price", "92.18", "92.18");

        let cell = table.selected_cell.as_ref().expect("cell is selected");
        assert_eq!(cell.row_index, 2);
        assert_eq!(cell.column, "price");
        assert_eq!(cell.raw_value, "92.18");

        table.clear_selection();
        assert!(table.selected_cell.is_none());
    }
}
