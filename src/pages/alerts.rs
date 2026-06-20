use crate::app_model::SelectedInstrument;
use crate::domain::{Alert, AlertSeverity, Fund};
use crate::filter::any_contains_ci;
use crate::pages::{format_source, header_cell, page_heading, sortable_header_cell};
use crate::table_state::{SortSpec, TableId, TableState};
use eframe::egui::{self, Color32};
use egui_extras::{Column, TableBuilder};
use std::cmp::Ordering;

const COL_SEVERITY: &str = "severity";
const COL_CATEGORY: &str = "category";
const COL_TITLE: &str = "title";
const COL_FUND: &str = "fund";
const COL_STATUS: &str = "status";
const COL_SOURCE: &str = "source";
const COL_READ: &str = "read";
const COL_DISMISSED: &str = "dismissed";
const COL_CREATED: &str = "created";

#[derive(Clone, Debug)]
pub struct AlertsState {
    pub table: TableState,
}

impl Default for AlertsState {
    fn default() -> Self {
        Self {
            table: TableState::new(TableId::Alerts),
        }
    }
}

pub fn render(
    ui: &mut egui::Ui,
    alerts: &mut [Alert],
    funds: &[Fund],
    selected: &mut SelectedInstrument,
    state: &mut AlertsState,
) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            page_heading(ui, "Alerts");
            ui.label("Read and dismissed state is local mock UI state.");
            ui.add_space(6.0);

            alert_totals(ui, alerts);
            ui.add_space(6.0);
            filters(ui, state);
            ui.add_space(4.0);

            let filtered_indices = visible_alert_indices(alerts, state);
            state.table.selection.retain_visible(&filtered_indices);
            ui.label(
                egui::RichText::new(format!(
                    "Alert rows ({}/{})",
                    filtered_indices.len(),
                    alerts.len()
                ))
                .strong(),
            );

            TableBuilder::new(ui)
                .id_salt("alerts_table")
                .striped(true)
                .resizable(true)
                .max_scroll_height(540.0)
                .column(Column::initial(82.0).at_least(68.0))
                .column(Column::initial(108.0).at_least(84.0))
                .column(Column::initial(180.0).at_least(130.0).clip(true))
                .column(Column::initial(330.0).at_least(220.0).clip(true))
                .column(Column::initial(84.0).at_least(68.0))
                .column(Column::initial(84.0).at_least(68.0))
                .column(Column::initial(104.0).at_least(82.0))
                .column(Column::initial(64.0).at_least(52.0))
                .column(Column::initial(86.0).at_least(70.0))
                .column(Column::remainder().at_least(132.0))
                .header(18.0, |mut header| {
                    header.col(|ui| {
                        sortable_header_cell(ui, &mut state.table, COL_SEVERITY, "Severity")
                    });
                    header.col(|ui| {
                        sortable_header_cell(ui, &mut state.table, COL_CATEGORY, "Category")
                    });
                    header.col(|ui| sortable_header_cell(ui, &mut state.table, COL_TITLE, "Title"));
                    header.col(|ui| header_cell(ui, "Message"));
                    header.col(|ui| sortable_header_cell(ui, &mut state.table, COL_FUND, "Fund"));
                    header
                        .col(|ui| sortable_header_cell(ui, &mut state.table, COL_STATUS, "Status"));
                    header
                        .col(|ui| sortable_header_cell(ui, &mut state.table, COL_SOURCE, "Source"));
                    header.col(|ui| sortable_header_cell(ui, &mut state.table, COL_READ, "Read"));
                    header.col(|ui| {
                        sortable_header_cell(ui, &mut state.table, COL_DISMISSED, "Dismissed")
                    });
                    header.col(|ui| {
                        sortable_header_cell(ui, &mut state.table, COL_CREATED, "Created")
                    });
                })
                .body(|mut body| {
                    for index in filtered_indices {
                        let alert = &mut alerts[index];
                        body.row(22.0, |mut row| {
                            row.col(|ui| {
                                ui.colored_label(
                                    severity_color(alert.severity),
                                    alert.severity.as_str(),
                                );
                            });
                            row.col(|ui| {
                                ui.label(&alert.category);
                            });
                            row.col(|ui| {
                                let response = ui
                                    .selectable_label(
                                        state.table.selection.is_selected(index),
                                        &alert.title,
                                    )
                                    .on_hover_text(format!("alert_id: {}", alert.id));
                                if response.clicked() {
                                    state.table.select(index);
                                }
                                response.context_menu(|ui| {
                                    if ui.button("Copy Alert Title").clicked() {
                                        ui.copy_text(alert.title.clone());
                                        ui.close();
                                    }
                                    if ui.button("Show Source").clicked() {
                                        ui.copy_text(format_source(&alert.source));
                                        ui.close();
                                    }
                                    if ui.button("Open Related Instrument").clicked() {
                                        if let Some(ticker) = alert.fund_ticker.as_deref() {
                                            select_ticker(funds, ticker, selected);
                                        }
                                        state.table.select(index);
                                        ui.close();
                                    }
                                });
                            });
                            row.col(|ui| {
                                ui.label(&alert.message);
                            });
                            row.col(|ui| {
                                if let Some(ticker) = alert.fund_ticker.as_deref() {
                                    let is_selected = selected_ticker(selected, funds)
                                        == Some(ticker)
                                        || state.table.selection.is_selected(index);
                                    if ui.selectable_label(is_selected, ticker).clicked() {
                                        state.table.select(index);
                                        select_ticker(funds, ticker, selected);
                                    }
                                } else {
                                    ui.monospace("-");
                                }
                            });
                            row.col(|ui| {
                                ui.label(&alert.status);
                            });
                            row.col(|ui| {
                                ui.monospace(format_source(&alert.source));
                            });
                            row.col(|ui| {
                                ui.checkbox(&mut alert.read, "");
                            });
                            row.col(|ui| {
                                ui.checkbox(&mut alert.dismissed, "");
                            });
                            row.col(|ui| {
                                ui.label(&alert.created_time);
                            });
                        });
                    }
                });
        });
}

pub fn handle_keyboard(
    ctx: &egui::Context,
    alerts: &[Alert],
    funds: &[Fund],
    selected: &mut SelectedInstrument,
    state: &mut AlertsState,
) -> bool {
    if ctx.text_edit_focused() {
        return false;
    }

    let visible_indices = visible_alert_indices(alerts, state);
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
        state.table.selection.move_by(&visible_indices, -1);
    }
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
        state.table.selection.move_by(&visible_indices, 1);
    }

    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        if state.table.selected_index().is_none() {
            state.table.selection.move_by(&visible_indices, 1);
        }
        if let Some(alert) = state
            .table
            .selected_index()
            .and_then(|index| alerts.get(index))
            && let Some(ticker) = alert.fund_ticker.as_deref()
        {
            select_ticker(funds, ticker, selected);
            return true;
        }
    }

    false
}

fn filters(ui: &mut egui::Ui, state: &mut AlertsState) {
    ui.horizontal(|ui| {
        ui.label("Filter");
        ui.add_sized(
            [260.0, 20.0],
            egui::TextEdit::singleline(&mut state.table.filter)
                .hint_text("severity / category / ticker / status"),
        );
        if ui.button("Clear").clicked() {
            state.table.filter.clear();
            state.table.clear_selection();
        }
    });
}

fn alert_matches(alert: &Alert, filter: &str) -> bool {
    any_contains_ci(
        [
            alert.severity.as_str(),
            alert.category.as_str(),
            alert.title.as_str(),
            alert.message.as_str(),
            alert.fund_ticker.as_deref().unwrap_or("-"),
            alert.status.as_str(),
            alert.source.as_str(),
            alert.created_time.as_str(),
        ],
        filter,
    )
}

fn visible_alert_indices(alerts: &[Alert], state: &AlertsState) -> Vec<usize> {
    let mut indices = alerts
        .iter()
        .enumerate()
        .filter(|(_, alert)| alert_matches(alert, &state.table.filter))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    sort_alert_indices(alerts, &mut indices, state.table.sort.as_ref());
    indices
}

fn sort_alert_indices(alerts: &[Alert], indices: &mut [usize], sort: Option<&SortSpec>) {
    let Some(sort) = sort else {
        return;
    };

    indices.sort_by(|left, right| {
        sort.direction
            .apply(compare_alerts(
                &alerts[*left],
                &alerts[*right],
                &sort.column,
            ))
            .then_with(|| alerts[*left].created_time.cmp(&alerts[*right].created_time))
    });
}

fn compare_alerts(left: &Alert, right: &Alert, column: &str) -> Ordering {
    match column {
        COL_SEVERITY => severity_rank(left.severity).cmp(&severity_rank(right.severity)),
        COL_CATEGORY => left.category.cmp(&right.category),
        COL_TITLE => left.title.cmp(&right.title),
        COL_FUND => left.fund_ticker.cmp(&right.fund_ticker),
        COL_STATUS => left.status.cmp(&right.status),
        COL_SOURCE => left.source.cmp(&right.source),
        COL_READ => left.read.cmp(&right.read),
        COL_DISMISSED => left.dismissed.cmp(&right.dismissed),
        COL_CREATED => left.created_time.cmp(&right.created_time),
        _ => Ordering::Equal,
    }
}

fn severity_rank(severity: AlertSeverity) -> u8 {
    match severity {
        AlertSeverity::Info => 0,
        AlertSeverity::Warning => 1,
        AlertSeverity::Critical => 2,
    }
}

fn alert_totals(ui: &mut egui::Ui, alerts: &[Alert]) {
    let unread = alerts.iter().filter(|alert| !alert.read).count();
    let critical = alerts
        .iter()
        .filter(|alert| alert.severity == AlertSeverity::Critical)
        .count();
    let dismissed = alerts.iter().filter(|alert| alert.dismissed).count();

    egui::Grid::new("alerts_totals_grid")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            ui.label("Unread");
            ui.monospace(unread.to_string());
            ui.end_row();
            ui.label("Critical");
            ui.monospace(critical.to_string());
            ui.end_row();
            ui.label("Dismissed");
            ui.monospace(dismissed.to_string());
            ui.end_row();
        });
}

fn severity_color(severity: AlertSeverity) -> Color32 {
    match severity {
        AlertSeverity::Info => Color32::from_rgb(120, 170, 220),
        AlertSeverity::Warning => Color32::from_rgb(220, 176, 82),
        AlertSeverity::Critical => Color32::from_rgb(230, 110, 95),
    }
}

fn select_ticker(funds: &[Fund], ticker: &str, selected: &mut SelectedInstrument) {
    if let Some((fund, listing)) = funds.iter().find_map(|fund| {
        fund.listings
            .iter()
            .find(|listing| listing.ticker == ticker)
            .map(|listing| (fund, listing))
    }) {
        selected.select_listing(fund.id.clone(), listing.id.clone());
    }
}

fn selected_ticker<'a>(selected: &SelectedInstrument, funds: &'a [Fund]) -> Option<&'a str> {
    let listing_id = selected.listing_id.as_deref()?;
    funds
        .iter()
        .flat_map(|fund| fund.listings.iter())
        .find(|listing| listing.id == listing_id)
        .map(|listing| listing.ticker.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(severity: AlertSeverity, created_time: &str) -> Alert {
        Alert {
            id: created_time.to_owned(),
            severity,
            category: "Prices".to_owned(),
            title: "Alert".to_owned(),
            message: "Message".to_owned(),
            fund_ticker: Some("VUSA".to_owned()),
            status: "OPEN".to_owned(),
            source: "mock".to_owned(),
            read: false,
            dismissed: false,
            created_time: created_time.to_owned(),
        }
    }

    #[test]
    fn sorts_alerts_by_severity_desc() {
        let alerts = vec![
            alert(AlertSeverity::Info, "2026-06-18"),
            alert(AlertSeverity::Critical, "2026-06-20"),
        ];
        let mut state = AlertsState::default();
        state.table.toggle_sort(COL_SEVERITY);
        state.table.toggle_sort(COL_SEVERITY);

        assert_eq!(visible_alert_indices(&alerts, &state), vec![1, 0]);
    }
}
