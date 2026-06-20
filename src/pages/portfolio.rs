use crate::app_model::SelectedInstrument;
use crate::charts::PlotRequest;
use crate::compute::portfolio::{PositionOverride, PositionOverrideField, apply_position_override};
use crate::domain::{AnalysisSubject, DataFreshness, PortfolioSummary, Position, Workspace};
use crate::filter::any_contains_ci;
use crate::pages::{
    Page, format_money, format_number, format_pct, format_signed_money, format_source, header_cell,
    metric_cell, page_heading, sortable_header_cell,
};
use crate::table_state::{EditableCell, SortSpec, TableId, TableState};
use crate::timeseries::TimeSeriesKind;
use eframe::egui::{self, Color32};
use egui_extras::{Column, TableBuilder};
use std::cmp::Ordering;

const COL_TICKER: &str = "ticker";
const COL_MARKET_VALUE: &str = "market_value";
const COL_WEIGHT: &str = "weight";
const COL_TRAILING_YIELD: &str = "trailing_yield";
const COL_PROJECTED_INCOME: &str = "projected_income";
const COL_FRESHNESS: &str = "freshness";
const COL_UNITS: &str = "units";
const COL_PRICE: &str = "price";

#[derive(Clone, Debug)]
pub struct PortfolioState {
    pub table: TableState,
    pub overrides: Vec<PositionOverride>,
    pub edit_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortfolioAction {
    OpenPosition {
        subject: AnalysisSubject,
        label: String,
        breadcrumbs: Vec<String>,
    },
    Plot(PlotRequest),
    ClearRowOverrides {
        listing_id: String,
    },
    Navigate(Page),
    Feedback(String),
}

impl Default for PortfolioState {
    fn default() -> Self {
        Self {
            table: TableState::new(TableId::PortfolioPositions),
            overrides: Vec::new(),
            edit_error: None,
        }
    }
}

pub fn render(
    ui: &mut egui::Ui,
    workspace: &Workspace,
    summary: &mut PortfolioSummary,
    positions: &mut [Position],
    selected: &mut SelectedInstrument,
    state: &mut PortfolioState,
) -> Option<PortfolioAction> {
    let mut action = None;
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            page_heading(
                ui,
                &format!(
                    "Portfolio | WS: {} | {} | {} positions | {} stale | {}",
                    workspace.name,
                    summary.base_currency,
                    summary.position_count,
                    summary.stale_warning_count,
                    format_source("mock")
                ),
            );
            summary_grid(ui, summary);
            ui.add_space(6.0);
            position_actions(ui, workspace, positions, selected, state, &mut action);
            position_filter(ui, state);
            ui.add_space(4.0);
            if action.is_none() {
                action = positions_table(ui, workspace, summary, positions, selected, state);
            }
        });
    action
}

pub fn handle_keyboard(
    ctx: &egui::Context,
    positions: &[Position],
    selected: &mut SelectedInstrument,
    state: &mut PortfolioState,
) -> bool {
    if ctx.text_edit_focused() || state.table.edit.is_editing() {
        return false;
    }

    let visible_indices = visible_position_indices(positions, state);
    let mut moved = None;

    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
        moved = state.table.selection.move_by(&visible_indices, -1);
    }
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
        moved = state.table.selection.move_by(&visible_indices, 1);
    }

    if let Some(index) = moved
        && let Some(position) = positions.get(index)
    {
        selected.select_listing(position.fund_id.clone(), position.listing_id.clone());
    }

    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        if state.table.selected_index().is_none() {
            state.table.selection.move_by(&visible_indices, 1);
        }
        if let Some(index) = state.table.selected_index()
            && let Some(position) = positions.get(index)
        {
            selected.select_listing(position.fund_id.clone(), position.listing_id.clone());
            return true;
        }
    }

    false
}

fn summary_grid(ui: &mut egui::Ui, summary: &PortfolioSummary) {
    egui::Grid::new("portfolio_summary_grid")
        .num_columns(4)
        .min_col_width((ui.available_width() / 4.4).clamp(150.0, 240.0))
        .striped(true)
        .show(ui, |ui| {
            metric_cell(
                ui,
                "Total value",
                format_money(&summary.base_currency, summary.total_value),
            );
            metric_cell(
                ui,
                "Daily change",
                format_signed_money(&summary.base_currency, summary.daily_change),
            );
            metric_cell(
                ui,
                "Unrealised gain/loss",
                format_signed_money(&summary.base_currency, summary.unrealised_gain_loss),
            );
            metric_cell(
                ui,
                "TTM income",
                format_money(&summary.base_currency, summary.trailing_12m_income),
            );
            ui.end_row();

            metric_cell(
                ui,
                "Projected annual income",
                format_money(&summary.base_currency, summary.projected_annual_income),
            );
            metric_cell(ui, "Base currency", summary.base_currency.clone());
            metric_cell(ui, "Positions", summary.position_count.to_string());
            metric_cell(
                ui,
                "Stale data warnings",
                summary.stale_warning_count.to_string(),
            );
            ui.end_row();
        });
}

fn position_filter(ui: &mut egui::Ui, state: &mut PortfolioState) {
    ui.horizontal(|ui| {
        ui.label("Filter");
        ui.add_sized(
            [(ui.available_width() * 0.28).clamp(220.0, 360.0), 20.0],
            egui::TextEdit::singleline(&mut state.table.filter)
                .hint_text("ticker / name / isin / ccy"),
        )
        .on_hover_text(
            "Filter the local portfolio table by ticker, name, ISIN, currency, status, or source.",
        );
        if ui.button("Clear").clicked() {
            state.table.filter.clear();
            state.table.clear_selection();
            state.table.edit.cancel();
            state.edit_error = None;
        }
        if !state.overrides.is_empty() {
            ui.monospace(format!("MANUAL {}", state.overrides.len()));
        }
        if let Some(error) = state.edit_error.as_deref() {
            ui.colored_label(Color32::from_rgb(230, 110, 95), error);
        }
    });
}

fn position_actions(
    ui: &mut egui::Ui,
    workspace: &Workspace,
    positions: &mut [Position],
    selected: &SelectedInstrument,
    state: &mut PortfolioState,
    action: &mut Option<PortfolioAction>,
) {
    ui.horizontal_wrapped(|ui| {
        if ui.button("Plot Portfolio Value").clicked() {
            *action = Some(PortfolioAction::Plot(PlotRequest::new(
                AnalysisSubject::WorkspacePortfolio(workspace.id.clone()),
                TimeSeriesKind::PortfolioValue,
                format!("{} value", workspace.name),
            )));
        }

        let selected_position = state
            .table
            .selected_index()
            .and_then(|index| positions.get(index));
        let has_selected_position = selected_position.is_some();

        if ui
            .add_enabled(has_selected_position, egui::Button::new("Open"))
            .clicked()
            && let Some(position) = selected_position
        {
            *action = Some(open_position_action(workspace, position));
        }
        if ui
            .add_enabled(has_selected_position, egui::Button::new("Plot Price"))
            .clicked()
            && let Some(position) = selected_position
        {
            *action = Some(PortfolioAction::Plot(plot_position(
                position,
                TimeSeriesKind::Price,
            )));
        }
        if ui
            .add_enabled(has_selected_position, egui::Button::new("Plot Value"))
            .clicked()
            && let Some(position) = selected_position
        {
            *action = Some(PortfolioAction::Plot(plot_position(
                position,
                TimeSeriesKind::MarketValue,
            )));
        }
        if ui
            .add_enabled(has_selected_position, egui::Button::new("Explain Value"))
            .clicked()
            && let Some(position) = selected_position
        {
            *action = Some(PortfolioAction::Feedback(format!(
                "CMD: explain {} market value in inspector/Analytics",
                position.ticker
            )));
        }
        if ui
            .add_enabled(
                selected.listing_id.as_ref().is_some_and(|listing_id| {
                    state
                        .overrides
                        .iter()
                        .any(|position_override| position_override.listing_id == *listing_id)
                }),
                egui::Button::new("Clear Row Overrides"),
            )
            .clicked()
            && let Some(listing_id) = selected.listing_id.as_deref()
        {
            *action = Some(PortfolioAction::ClearRowOverrides {
                listing_id: listing_id.to_owned(),
            });
        }
    });
}

fn positions_table(
    ui: &mut egui::Ui,
    workspace: &Workspace,
    summary: &mut PortfolioSummary,
    positions: &mut [Position],
    selected: &mut SelectedInstrument,
    state: &mut PortfolioState,
) -> Option<PortfolioAction> {
    let mut action = None;
    let base_currency = summary.base_currency.clone();
    let visible_indices = visible_position_indices(positions, state);
    state.table.selection.retain_visible(&visible_indices);
    let table_height = (ui.available_height() - 8.0).max(260.0);

    ui.label(
        egui::RichText::new(format!(
            "ETF positions ({}/{})",
            visible_indices.len(),
            positions.len()
        ))
        .strong(),
    );

    TableBuilder::new(ui)
        .id_salt("portfolio_positions_table")
        .striped(true)
        .resizable(true)
        .auto_shrink(false)
        .max_scroll_height(table_height)
        .column(Column::initial(64.0).at_least(54.0))
        .column(Column::initial(260.0).at_least(180.0).clip(true))
        .column(Column::initial(118.0).at_least(100.0))
        .column(Column::initial(72.0).at_least(60.0))
        .column(Column::initial(76.0).at_least(64.0))
        .column(Column::initial(78.0).at_least(64.0))
        .column(Column::initial(82.0).at_least(68.0))
        .column(Column::initial(112.0).at_least(92.0))
        .column(Column::initial(86.0).at_least(72.0))
        .column(Column::initial(88.0).at_least(74.0))
        .column(Column::initial(112.0).at_least(92.0))
        .column(Column::initial(112.0).at_least(92.0))
        .column(Column::remainder().at_least(104.0))
        .header(18.0, |mut header| {
            header.col(|ui| sortable_header_cell(ui, &mut state.table, COL_TICKER, "Ticker"));
            header.col(|ui| header_cell(ui, "Name"));
            header.col(|ui| header_cell(ui, "ISIN"));
            header.col(|ui| header_cell(ui, "Ccy"));
            header.col(|ui| header_cell(ui, "Units"));
            header.col(|ui| header_cell(ui, "Price"));
            header.col(|ui| header_cell(ui, "Daily"));
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.table, COL_MARKET_VALUE, "Market value");
            });
            header.col(|ui| sortable_header_cell(ui, &mut state.table, COL_WEIGHT, "Weight"));
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.table, COL_TRAILING_YIELD, "TTM yield");
            });
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.table, COL_PROJECTED_INCOME, "Proj. income");
            });
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.table, COL_FRESHNESS, "Freshness");
            });
            header.col(|ui| header_cell(ui, "Source"));
        })
        .body(|mut body| {
            for index in visible_indices {
                let position = positions[index].clone();
                let row_has_override = state
                    .overrides
                    .iter()
                    .any(|position_override| position_override.listing_id == position.listing_id);
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        let is_selected = state.table.selection.is_selected(index)
                            || selected.fund_id.as_deref() == Some(&position.fund_id);
                        let response = ui
                            .selectable_label(is_selected, &position.ticker)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if response.clicked() {
                            select_position(&position, selected, state, index);
                        }
                        if response.double_clicked() {
                            select_position(&position, selected, state, index);
                            action = Some(open_position_action(workspace, &position));
                        }
                        response.context_menu(|ui| {
                            if ui.button("Open").clicked() {
                                action = Some(open_position_action(workspace, &position));
                                ui.close();
                            }
                            if ui.button("Make Active").clicked() {
                                action = Some(open_position_action(workspace, &position));
                                ui.close();
                            }
                            if ui.button("Plot Price").clicked() {
                                action = Some(PortfolioAction::Plot(plot_position(
                                    &position,
                                    TimeSeriesKind::Price,
                                )));
                                ui.close();
                            }
                            if ui.button("Plot Value").clicked() {
                                action = Some(PortfolioAction::Plot(plot_position(
                                    &position,
                                    TimeSeriesKind::MarketValue,
                                )));
                                ui.close();
                            }
                            if ui.button("Explain Value").clicked() {
                                action = Some(PortfolioAction::Feedback(format!(
                                    "CMD: explain {} market value in inspector/Analytics",
                                    position.ticker
                                )));
                                ui.close();
                            }
                            if ui.button("Edit Override").clicked() {
                                state.table.edit.begin(
                                    EditableCell::new(state.table.id, index, COL_PRICE),
                                    format!("{:.2}", position.price),
                                );
                                state.edit_error = None;
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    row_has_override,
                                    egui::Button::new("Clear Row Overrides"),
                                )
                                .clicked()
                            {
                                action = Some(PortfolioAction::ClearRowOverrides {
                                    listing_id: position.listing_id.clone(),
                                });
                                ui.close();
                            }
                            if ui.button("Compare").clicked() {
                                action = Some(PortfolioAction::Navigate(Page::Compare));
                                ui.close();
                            }
                            if ui.button("Source").clicked() {
                                ui.copy_text(format_source(&position.source));
                                action = Some(PortfolioAction::Feedback(format!(
                                    "CMD: source {} {}",
                                    position.ticker,
                                    format_source(&position.source)
                                )));
                                ui.close();
                            }
                            if ui.button("Copy Ticker").clicked() {
                                ui.copy_text(position.ticker.clone());
                                action = Some(PortfolioAction::Feedback(format!(
                                    "COPIED: {}",
                                    position.ticker
                                )));
                                ui.close();
                            }
                            if ui.button("Copy ISIN").clicked() {
                                ui.copy_text(position.isin.clone());
                                action = Some(PortfolioAction::Feedback(format!(
                                    "COPIED: {}",
                                    position.isin
                                )));
                                ui.close();
                            }
                            if ui.button("Copy Value").clicked() {
                                let value = format_money(&base_currency, position.market_value);
                                ui.copy_text(value.clone());
                                action =
                                    Some(PortfolioAction::Feedback(format!("COPIED: {value}")));
                                ui.close();
                            }
                            if ui.button("Copy Row").clicked() {
                                let row_text = position_copy_text(&position, &base_currency);
                                ui.copy_text(row_text);
                                action = Some(PortfolioAction::Feedback(
                                    "COPIED: row summary".to_owned(),
                                ));
                                ui.close();
                            }
                        });
                        response.on_hover_text(format!(
                            "fund_id: {}\nlisting_id: {}",
                            position.fund_id, position.listing_id
                        ));
                    });
                    row.col(|ui| {
                        ui.label(&position.name);
                    });
                    row.col(|ui| {
                        ui.monospace(&position.isin);
                    });
                    row.col(|ui| {
                        ui.label(&position.listing_currency);
                    });
                    row.col(|ui| {
                        editable_number_cell(
                            ui,
                            summary,
                            positions,
                            selected,
                            state,
                            &position,
                            index,
                            COL_UNITS,
                            PositionOverrideField::Units,
                            position.units,
                            2,
                        );
                    });
                    row.col(|ui| {
                        editable_number_cell(
                            ui,
                            summary,
                            positions,
                            selected,
                            state,
                            &position,
                            index,
                            COL_PRICE,
                            PositionOverrideField::Price,
                            position.price,
                            2,
                        );
                    });
                    row.col(|ui| {
                        ui.label(format_signed_money(
                            &position.listing_currency,
                            position.daily_change,
                        ));
                    });
                    row.col(|ui| {
                        let value = format_money(&base_currency, position.market_value);
                        ui.label(if row_has_override {
                            format!("{value} DERIVED")
                        } else {
                            value
                        });
                    });
                    row.col(|ui| {
                        ui.label(format_pct(position.portfolio_weight_pct));
                    });
                    row.col(|ui| {
                        editable_number_cell(
                            ui,
                            summary,
                            positions,
                            selected,
                            state,
                            &position,
                            index,
                            COL_TRAILING_YIELD,
                            PositionOverrideField::TrailingYieldPct,
                            position.trailing_yield_pct,
                            2,
                        );
                    });
                    row.col(|ui| {
                        let value = format_money(&base_currency, position.projected_income);
                        ui.label(if row_has_override {
                            format!("{value} EST")
                        } else {
                            value
                        });
                    });
                    row.col(|ui| {
                        ui.colored_label(
                            freshness_color(position.freshness),
                            position.freshness.as_str(),
                        );
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&position.source));
                    });
                });
            }
        });
    action
}

#[allow(clippy::too_many_arguments)]
fn editable_number_cell(
    ui: &mut egui::Ui,
    summary: &mut PortfolioSummary,
    positions: &mut [Position],
    selected: &mut SelectedInstrument,
    state: &mut PortfolioState,
    position: &Position,
    row_index: usize,
    column: &str,
    field: PositionOverrideField,
    value: f64,
    decimals: usize,
) {
    if state
        .table
        .edit
        .is_editing_cell(state.table.id, row_index, column)
    {
        let response = ui
            .add_sized(
                [72.0, 18.0],
                egui::TextEdit::singleline(&mut state.table.edit.draft),
            )
            .on_hover_cursor(egui::CursorIcon::Text);
        response.request_focus();

        if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            commit_number_edit(summary, positions, state, &position.listing_id, field);
        }
        return;
    }

    let is_manual = state.overrides.iter().any(|position_override| {
        position_override.listing_id == position.listing_id && position_override.field == field
    });
    let display_value = format_number(value, decimals);
    let display_value = if is_manual {
        format!("{display_value} MANUAL")
    } else {
        display_value
    };
    let response = ui
        .add(egui::Label::new(display_value).sense(egui::Sense::click()))
        .on_hover_text("Editable cell. Click selects/copies this cell; double-click edits. Enter commits; Esc cancels.")
        .on_hover_cursor(egui::CursorIcon::Cell);
    if response.clicked() {
        select_position(position, selected, state, row_index);
        state.table.select_cell(
            row_index,
            column,
            format_number(value, decimals),
            format!("{:.*}", decimals, value),
        );
    }
    if response.double_clicked() {
        select_position(position, selected, state, row_index);
        state.table.edit.begin(
            EditableCell::new(state.table.id, row_index, column),
            format!("{:.*}", decimals, value),
        );
        state.edit_error = None;
    }
}

fn commit_number_edit(
    summary: &mut PortfolioSummary,
    positions: &mut [Position],
    state: &mut PortfolioState,
    listing_id: &str,
    field: PositionOverrideField,
) {
    let value = match parse_edit_value(&state.table.edit.draft) {
        Ok(value) => value,
        Err(message) => {
            state.edit_error = Some(message);
            return;
        }
    };

    match apply_position_override(positions, &summary.base_currency, listing_id, field, value) {
        Ok(new_summary) => {
            *summary = new_summary;
            upsert_override(&mut state.overrides, listing_id, field, value);
            state.table.edit.cancel();
            state.edit_error = None;
        }
        Err(err) => {
            state.edit_error = Some(format!("EDIT: {err}"));
        }
    }
}

fn parse_edit_value(raw: &str) -> Result<f64, String> {
    raw.trim()
        .replace(',', "")
        .parse::<f64>()
        .map_err(|_| format!("EDIT: invalid number '{}'", raw.trim()))
}

fn upsert_override(
    overrides: &mut Vec<PositionOverride>,
    listing_id: &str,
    field: PositionOverrideField,
    value: f64,
) {
    if let Some(position_override) = overrides.iter_mut().find(|position_override| {
        position_override.listing_id == listing_id && position_override.field == field
    }) {
        position_override.value = value;
    } else {
        overrides.push(PositionOverride::new(listing_id, field, value));
    }
}

fn open_position_action(workspace: &Workspace, position: &Position) -> PortfolioAction {
    PortfolioAction::OpenPosition {
        subject: AnalysisSubject::FundListing {
            fund_id: position.fund_id.clone(),
            listing_id: position.listing_id.clone(),
        },
        label: position.ticker.clone(),
        breadcrumbs: vec![workspace.name.clone(), position.ticker.clone()],
    }
}

fn plot_position(position: &Position, kind: TimeSeriesKind) -> PlotRequest {
    PlotRequest::new(
        AnalysisSubject::FundListing {
            fund_id: position.fund_id.clone(),
            listing_id: position.listing_id.clone(),
        },
        kind,
        format!("{} {}", position.ticker, kind.as_str()),
    )
}

fn position_copy_text(position: &Position, base_currency: &str) -> String {
    [
        position.ticker.clone(),
        position.isin.clone(),
        position.name.clone(),
        format_money(base_currency, position.market_value),
        format_pct(position.portfolio_weight_pct),
        format_source(&position.source),
    ]
    .join("\t")
}

fn select_position(
    position: &Position,
    selected: &mut SelectedInstrument,
    state: &mut PortfolioState,
    index: usize,
) {
    state.table.select(index);
    selected.select_listing(position.fund_id.clone(), position.listing_id.clone());
}

fn visible_position_indices(positions: &[Position], state: &PortfolioState) -> Vec<usize> {
    let mut indices = positions
        .iter()
        .enumerate()
        .filter(|(_, position)| position_matches(position, &state.table.filter))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();

    sort_position_indices(positions, &mut indices, state.table.sort.as_ref());
    indices
}

fn sort_position_indices(positions: &[Position], indices: &mut [usize], sort: Option<&SortSpec>) {
    let Some(sort) = sort else {
        return;
    };

    indices.sort_by(|left, right| {
        sort.direction
            .apply(compare_positions(
                &positions[*left],
                &positions[*right],
                &sort.column,
            ))
            .then_with(|| positions[*left].ticker.cmp(&positions[*right].ticker))
    });
}

fn compare_positions(left: &Position, right: &Position, column: &str) -> Ordering {
    match column {
        COL_TICKER => left.ticker.cmp(&right.ticker),
        COL_MARKET_VALUE => left.market_value.total_cmp(&right.market_value),
        COL_WEIGHT => left
            .portfolio_weight_pct
            .total_cmp(&right.portfolio_weight_pct),
        COL_TRAILING_YIELD => left.trailing_yield_pct.total_cmp(&right.trailing_yield_pct),
        COL_PROJECTED_INCOME => left.projected_income.total_cmp(&right.projected_income),
        COL_FRESHNESS => left.freshness.as_str().cmp(right.freshness.as_str()),
        _ => Ordering::Equal,
    }
}

fn position_matches(position: &Position, filter: &str) -> bool {
    any_contains_ci(
        [
            position.ticker.as_str(),
            position.name.as_str(),
            position.isin.as_str(),
            position.listing_currency.as_str(),
            position.freshness.as_str(),
            position.source.as_str(),
        ],
        filter,
    )
}

fn freshness_color(freshness: DataFreshness) -> Color32 {
    match freshness {
        DataFreshness::Fresh => Color32::from_rgb(120, 190, 120),
        DataFreshness::Stale => Color32::from_rgb(220, 176, 82),
        DataFreshness::BackfillPending => Color32::from_rgb(100, 170, 220),
    }
}
