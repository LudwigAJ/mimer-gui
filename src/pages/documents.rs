use crate::app_model::SelectedInstrument;
use crate::compute::diff::{DiffStatus, mock_entity_diffs};
use crate::domain::{DocumentSnapshot, Fund};
use crate::filter::any_contains_ci;
use crate::format::{fmt_date_str, fmt_status};
use crate::pages::format_source;
use crate::pages::{header_cell, page_heading};
use crate::table_state::{TableId, TableState};
use eframe::egui;
use egui_extras::{Column, TableBuilder};

#[derive(Clone, Debug)]
pub struct DocumentsState {
    pub table: TableState,
}

impl Default for DocumentsState {
    fn default() -> Self {
        Self {
            table: TableState::new(TableId::Documents),
        }
    }
}

pub fn render(
    ui: &mut egui::Ui,
    documents: &[DocumentSnapshot],
    funds: &[Fund],
    selected: &mut SelectedInstrument,
    state: &mut DocumentsState,
) -> bool {
    let mut open_diff = false;
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            page_heading(ui, "Documents");
            ui.label("Document snapshot metadata and change placeholders.");
            ui.add_space(6.0);
            filters(ui, state);
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    open_diff = documents_table(ui, documents, funds, selected, state);
                });
                ui.separator();
                ui.vertical(|ui| document_diff_panel(ui, documents, state));
            });
        });
    open_diff
}

pub fn handle_keyboard(
    ctx: &egui::Context,
    documents: &[DocumentSnapshot],
    funds: &[Fund],
    selected: &mut SelectedInstrument,
    state: &mut DocumentsState,
) -> bool {
    if ctx.text_edit_focused() {
        return false;
    }

    let visible_indices = visible_document_indices(documents, state);
    let mut moved = None;
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
        moved = state.table.selection.move_by(&visible_indices, -1);
    }
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
        moved = state.table.selection.move_by(&visible_indices, 1);
    }
    if let Some(index) = moved
        && let Some(document) = documents.get(index)
    {
        select_fund_or_listing(funds, document, selected);
    }

    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        if state.table.selected_index().is_none() {
            state.table.selection.move_by(&visible_indices, 1);
        }
        if let Some(index) = state.table.selected_index()
            && let Some(document) = documents.get(index)
        {
            select_fund_or_listing(funds, document, selected);
            return true;
        }
    }

    false
}

fn filters(ui: &mut egui::Ui, state: &mut DocumentsState) {
    ui.horizontal(|ui| {
        ui.label("Filter");
        ui.add_sized(
            [250.0, 20.0],
            egui::TextEdit::singleline(&mut state.table.filter)
                .hint_text("ticker / type / status / source"),
        );
        if ui.button("Clear").clicked() {
            state.table.filter.clear();
            state.table.clear_selection();
        }
    });
}

fn documents_table(
    ui: &mut egui::Ui,
    documents: &[DocumentSnapshot],
    funds: &[Fund],
    selected: &mut SelectedInstrument,
    state: &mut DocumentsState,
) -> bool {
    let filtered_documents = visible_document_indices(documents, state);
    state.table.selection.retain_visible(&filtered_documents);
    let mut open_diff = false;

    ui.label(
        egui::RichText::new(format!(
            "Document snapshots ({}/{})",
            filtered_documents.len(),
            documents.len()
        ))
        .strong(),
    );

    TableBuilder::new(ui)
        .id_salt("documents_table")
        .striped(true)
        .resizable(true)
        .max_scroll_height(540.0)
        .column(Column::initial(78.0).at_least(64.0))
        .column(Column::initial(126.0).at_least(100.0))
        .column(Column::initial(104.0).at_least(86.0))
        .column(Column::initial(94.0).at_least(78.0))
        .column(Column::initial(160.0).at_least(120.0).clip(true))
        .column(Column::initial(118.0).at_least(90.0))
        .column(Column::remainder().at_least(130.0))
        .header(18.0, |mut header| {
            for label in [
                "ETF",
                "Document type",
                "Latest date",
                "Status",
                "Hash/change",
                "Source",
                "Last checked",
            ] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for index in filtered_documents {
                let document = &documents[index];
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        let is_selected = state.table.selection.is_selected(index)
                            || selected.fund_id.as_deref() == Some(document.fund_id.as_str());
                        let response = ui
                            .selectable_label(is_selected, &document.ticker)
                            .on_hover_text(format!("fund_id: {}", document.fund_id));
                        if response.clicked() {
                            state.table.select(index);
                            select_fund_or_listing(funds, document, selected);
                        }
                        if response.double_clicked() {
                            state.table.select(index);
                            select_fund_or_listing(funds, document, selected);
                            open_diff = true;
                        }
                    });
                    row.col(|ui| {
                        ui.label(&document.document_type);
                    });
                    row.col(|ui| {
                        ui.label(fmt_date_str(&document.latest_date));
                    });
                    row.col(|ui| {
                        ui.label(fmt_status(&document.status));
                    });
                    row.col(|ui| {
                        ui.label(&document.content_hash_change);
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&document.source));
                    });
                    row.col(|ui| {
                        ui.label(fmt_date_str(&document.last_checked));
                    });
                });
            }
        });
    open_diff
}

fn visible_document_indices(documents: &[DocumentSnapshot], state: &DocumentsState) -> Vec<usize> {
    documents
        .iter()
        .enumerate()
        .filter(|(_, document)| document_matches(document, &state.table.filter))
        .map(|(index, _)| index)
        .collect()
}

fn document_matches(document: &DocumentSnapshot, filter: &str) -> bool {
    any_contains_ci(
        [
            document.ticker.as_str(),
            document.document_type.as_str(),
            document.latest_date.as_str(),
            document.status.as_str(),
            document.content_hash_change.as_str(),
            document.source.as_str(),
            document.last_checked.as_str(),
        ],
        filter,
    )
}

fn document_diff_panel(ui: &mut egui::Ui, documents: &[DocumentSnapshot], state: &DocumentsState) {
    ui.set_min_width(300.0);
    ui.label(egui::RichText::new("Change review").strong());
    ui.label(egui::RichText::new("Mock 1-to-1 document/entity diffs.").weak());

    if let Some(document) = state
        .table
        .selected_index()
        .and_then(|index| documents.get(index))
    {
        ui.separator();
        ui.monospace(format!(
            "{} | {} | {}",
            document.ticker,
            document.document_type,
            fmt_status(&document.status)
        ));
        ui.monospace(format!("Hash: {}", document.content_hash_change));
    }

    let diffs = mock_entity_diffs();
    for diff in diffs.iter().take(2) {
        ui.separator();
        ui.monospace(format!(
            "{} | {} -> {}",
            diff.entity_name, diff.left_label, diff.right_label
        ));
        for field in &diff.fields {
            if field.status != DiffStatus::Unchanged {
                ui.horizontal(|ui| {
                    ui.label(&field.field_name);
                    ui.monospace(field.left_value.as_deref().unwrap_or("-"));
                    ui.label(">");
                    ui.monospace(field.right_value.as_deref().unwrap_or("-"));
                });
            }
        }
    }
}

fn select_fund_or_listing(
    funds: &[Fund],
    document: &DocumentSnapshot,
    selected: &mut SelectedInstrument,
) {
    let Some(fund) = funds.iter().find(|fund| fund.id == document.fund_id) else {
        selected.select_fund(document.fund_id.clone());
        return;
    };

    if let Some(listing) = fund
        .listings
        .iter()
        .find(|listing| listing.ticker == document.ticker)
        .or_else(|| fund.listings.first())
    {
        selected.select_listing(fund.id.clone(), listing.id.clone());
    } else {
        selected.select_fund(fund.id.clone());
    }
}
