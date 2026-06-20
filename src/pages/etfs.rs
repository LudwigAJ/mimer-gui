use crate::app_model::SelectedInstrument;
use crate::charts::PlotRequest;
use crate::domain::{AnalysisSubject, Fund};
use crate::filter::any_contains_ci;
use crate::pages::{
    Page, format_pct, format_source, header_cell, page_heading, sortable_header_cell,
};
use crate::table_state::{SortSpec, TableId, TableState};
use crate::timeseries::TimeSeriesKind;
use eframe::egui;
use egui_extras::{Column, TableBuilder};
use std::cmp::Ordering;

const COL_TICKER: &str = "ticker";
const COL_PROVIDER: &str = "provider";
const COL_OCF_TER: &str = "ocf_ter";
const COL_STATUS: &str = "status";
const COL_LAST_REFRESHED: &str = "last_refreshed";

#[derive(Clone, Debug)]
pub struct EtfsState {
    pub search: String,
    pub provider: String,
    pub status: String,
    pub table: TableState,
}

impl Default for EtfsState {
    fn default() -> Self {
        Self {
            search: String::new(),
            provider: String::new(),
            status: String::new(),
            table: TableState::new(TableId::EtfsFunds),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EtfsAction {
    OpenDetail,
    Plot(PlotRequest),
    Navigate(Page),
    Feedback(String),
}

pub fn render(
    ui: &mut egui::Ui,
    funds: &[Fund],
    selected: &mut SelectedInstrument,
    state: &mut EtfsState,
) -> Option<EtfsAction> {
    let mut action = None;
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            page_heading(ui, "ETFs");
            ui.label("Watched/shared fund reference data. JEPG/JEGP is modeled as one fund with multiple listings.");
            ui.add_space(6.0);
            filters(ui, funds, state);
            ui.add_space(6.0);

            let visible_indices = visible_fund_indices(funds, state);
            state.table.selection.retain_visible(&visible_indices);

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    action = funds_table(ui, funds, &visible_indices, selected, state);
                });
                ui.separator();
                ui.vertical(|ui| selected_fund_panel(ui, funds, selected));
            });
        });
    action
}

pub fn handle_keyboard(
    ctx: &egui::Context,
    funds: &[Fund],
    selected: &mut SelectedInstrument,
    state: &mut EtfsState,
) -> bool {
    if ctx.text_edit_focused() {
        return false;
    }

    let visible_indices = visible_fund_indices(funds, state);
    let mut moved = None;

    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
        moved = state.table.selection.move_by(&visible_indices, -1);
    }
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
        moved = state.table.selection.move_by(&visible_indices, 1);
    }

    if let Some(index) = moved
        && let Some(fund) = funds.get(index)
    {
        select_fund(fund, selected, state, index);
    }

    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        if state.table.selected_index().is_none() {
            state.table.selection.move_by(&visible_indices, 1);
        }
        if let Some(index) = state.table.selected_index()
            && let Some(fund) = funds.get(index)
        {
            select_fund(fund, selected, state, index);
            return true;
        }
    }

    false
}

fn filters(ui: &mut egui::Ui, funds: &[Fund], state: &mut EtfsState) {
    ui.horizontal(|ui| {
        ui.label("Filter");
        ui.add_sized(
            [220.0, 20.0],
            egui::TextEdit::singleline(&mut state.search).hint_text("ticker / name / isin"),
        );
        ui.label("Provider");
        egui::ComboBox::from_id_salt("etfs_provider_filter")
            .selected_text(filter_label(&state.provider))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.provider, String::new(), "all");
                for provider in unique_values(funds, |fund| fund.provider.as_str()) {
                    ui.selectable_value(&mut state.provider, provider.clone(), provider);
                }
            });
        ui.label("Status");
        egui::ComboBox::from_id_salt("etfs_status_filter")
            .selected_text(filter_label(&state.status))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.status, String::new(), "all");
                for status in unique_values(funds, |fund| fund.status.as_str()) {
                    ui.selectable_value(&mut state.status, status.clone(), status);
                }
            });
        if ui.button("Clear").clicked() {
            state.search.clear();
            state.provider.clear();
            state.status.clear();
            state.table.clear_selection();
        }
    });
}

fn funds_table(
    ui: &mut egui::Ui,
    funds: &[Fund],
    visible_indices: &[usize],
    selected: &mut SelectedInstrument,
    state: &mut EtfsState,
) -> Option<EtfsAction> {
    let mut action = None;
    TableBuilder::new(ui)
        .id_salt("etfs_fund_table")
        .striped(true)
        .resizable(true)
        .max_scroll_height(520.0)
        .column(Column::initial(88.0).at_least(76.0))
        .column(Column::initial(300.0).at_least(220.0).clip(true))
        .column(Column::initial(110.0).at_least(88.0))
        .column(Column::initial(116.0).at_least(100.0))
        .column(Column::initial(190.0).at_least(140.0).clip(true))
        .column(Column::initial(78.0).at_least(64.0))
        .column(Column::initial(110.0).at_least(88.0))
        .column(Column::initial(148.0).at_least(110.0).clip(true))
        .column(Column::initial(112.0).at_least(92.0))
        .column(Column::initial(130.0).at_least(108.0))
        .column(Column::remainder().at_least(104.0))
        .header(18.0, |mut header| {
            header.col(|ui| sortable_header_cell(ui, &mut state.table, COL_TICKER, "Ticker"));
            header.col(|ui| header_cell(ui, "Fund name"));
            header.col(|ui| sortable_header_cell(ui, &mut state.table, COL_PROVIDER, "Provider"));
            header.col(|ui| header_cell(ui, "ISIN"));
            header.col(|ui| header_cell(ui, "Strategy"));
            header.col(|ui| sortable_header_cell(ui, &mut state.table, COL_OCF_TER, "OCF/TER"));
            header.col(|ui| header_cell(ui, "Dist. freq"));
            header.col(|ui| header_cell(ui, "Replication/type"));
            header.col(|ui| sortable_header_cell(ui, &mut state.table, COL_STATUS, "Status"));
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.table, COL_LAST_REFRESHED, "Last refreshed");
            });
            header.col(|ui| header_cell(ui, "Source"));
        })
        .body(|mut body| {
            for index in visible_indices {
                let fund = &funds[*index];
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        let is_selected = state.table.selection.is_selected(*index)
                            || selected.fund_id.as_deref() == Some(&fund.id);
                        let response = ui.selectable_label(is_selected, listing_tickers(fund));
                        if response.clicked() {
                            select_fund(fund, selected, state, *index);
                        }
                        if response.double_clicked() {
                            select_fund(fund, selected, state, *index);
                            action = Some(EtfsAction::OpenDetail);
                        }
                        response.context_menu(|ui| {
                            if ui.button("Open").clicked() {
                                select_fund(fund, selected, state, *index);
                                action = Some(EtfsAction::OpenDetail);
                                ui.close();
                            }
                            if ui.button("Plot Price").clicked() {
                                select_fund(fund, selected, state, *index);
                                if let Some(request) = plot_fund(fund, TimeSeriesKind::Price) {
                                    action = Some(EtfsAction::Plot(request));
                                }
                                ui.close();
                            }
                            if ui.button("Plot NAV vs Price").clicked() {
                                select_fund(fund, selected, state, *index);
                                if let Some(request) = plot_fund(fund, TimeSeriesKind::Nav) {
                                    action = Some(EtfsAction::Plot(
                                        request.with_overlay(TimeSeriesKind::Price),
                                    ));
                                }
                                ui.close();
                            }
                            if ui.button("View Holdings").clicked() {
                                select_fund(fund, selected, state, *index);
                                action = Some(EtfsAction::Navigate(Page::Holdings));
                                ui.close();
                            }
                            if ui.button("View Documents").clicked() {
                                select_fund(fund, selected, state, *index);
                                action = Some(EtfsAction::Navigate(Page::Documents));
                                ui.close();
                            }
                            if ui.button("Compare").clicked() {
                                select_fund(fund, selected, state, *index);
                                action = Some(EtfsAction::Navigate(Page::Compare));
                                ui.close();
                            }
                            if ui.button("Show Source").clicked() {
                                ui.copy_text(format_source(&fund.source));
                                action = Some(EtfsAction::Feedback(format!(
                                    "CMD: source {} {}",
                                    listing_tickers(fund),
                                    format_source(&fund.source)
                                )));
                                ui.close();
                            }
                            if ui.button("Copy Row Label").clicked() {
                                ui.copy_text(format!("{} {}", listing_tickers(fund), fund.name));
                                ui.close();
                            }
                        });
                    });
                    row.col(|ui| {
                        ui.label(&fund.name);
                    });
                    row.col(|ui| {
                        ui.label(&fund.provider);
                    });
                    row.col(|ui| {
                        ui.monospace(&fund.isin);
                    });
                    row.col(|ui| {
                        ui.label(&fund.strategy);
                    });
                    row.col(|ui| {
                        ui.label(format_pct(f64::from(fund.ocf_ter_pct)));
                    });
                    row.col(|ui| {
                        ui.label(&fund.distribution_frequency);
                    });
                    row.col(|ui| {
                        ui.label(&fund.replication);
                    });
                    row.col(|ui| {
                        ui.label(&fund.status);
                    });
                    row.col(|ui| {
                        ui.label(&fund.last_refreshed);
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&fund.source));
                    });
                });
            }
        });
    action
}

fn visible_fund_indices(funds: &[Fund], state: &EtfsState) -> Vec<usize> {
    let mut indices = funds
        .iter()
        .enumerate()
        .filter(|(_, fund)| fund_matches(fund, state))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();

    sort_fund_indices(funds, &mut indices, state.table.sort.as_ref());
    indices
}

fn sort_fund_indices(funds: &[Fund], indices: &mut [usize], sort: Option<&SortSpec>) {
    let Some(sort) = sort else {
        return;
    };

    indices.sort_by(|left, right| {
        sort.direction
            .apply(compare_funds(&funds[*left], &funds[*right], &sort.column))
            .then_with(|| {
                first_listing_ticker(&funds[*left]).cmp(first_listing_ticker(&funds[*right]))
            })
    });
}

fn compare_funds(left: &Fund, right: &Fund, column: &str) -> Ordering {
    match column {
        COL_TICKER => first_listing_ticker(left).cmp(first_listing_ticker(right)),
        COL_PROVIDER => left.provider.cmp(&right.provider),
        COL_OCF_TER => left.ocf_ter_pct.total_cmp(&right.ocf_ter_pct),
        COL_STATUS => left.status.cmp(&right.status),
        COL_LAST_REFRESHED => left.last_refreshed.cmp(&right.last_refreshed),
        _ => Ordering::Equal,
    }
}

fn fund_matches(fund: &Fund, state: &EtfsState) -> bool {
    let search_matches = any_contains_ci(
        fund.listings
            .iter()
            .map(|listing| listing.ticker.as_str())
            .chain([
                fund.name.as_str(),
                fund.isin.as_str(),
                fund.provider.as_str(),
                fund.status.as_str(),
                fund.source.as_str(),
            ]),
        &state.search,
    );

    let provider_matches = state.provider.is_empty() || fund.provider == state.provider;
    let status_matches = state.status.is_empty() || fund.status == state.status;

    search_matches && provider_matches && status_matches
}

fn unique_values(funds: &[Fund], value: impl Fn(&Fund) -> &str) -> Vec<String> {
    let mut values = funds
        .iter()
        .map(|fund| value(fund).to_owned())
        .collect::<Vec<_>>();
    values.sort();
    values.dedup();
    values
}

fn filter_label(value: &str) -> &str {
    if value.is_empty() { "all" } else { value }
}

fn selected_fund_panel(ui: &mut egui::Ui, funds: &[Fund], selected: &SelectedInstrument) {
    ui.set_min_width(280.0);
    ui.label(egui::RichText::new("Selected fund").strong());
    let Some(fund_id) = selected.fund_id.as_deref() else {
        ui.label("Selected: -");
        return;
    };
    let Some(fund) = funds.iter().find(|fund| fund.id == fund_id) else {
        ui.label("Selected fund not found.");
        return;
    };

    egui::Grid::new("etfs_selected_fund_grid")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            ui.label("Name");
            ui.label(&fund.name);
            ui.end_row();
            ui.label("Provider");
            ui.label(&fund.provider);
            ui.end_row();
            ui.label("ISIN");
            ui.monospace(&fund.isin);
            ui.end_row();
            ui.label("Domicile");
            ui.label(&fund.domicile);
            ui.end_row();
            ui.label("Policy");
            ui.label(&fund.distribution_policy);
            ui.end_row();
            ui.label("Status");
            ui.label(&fund.status);
            ui.end_row();
            ui.label("Source");
            ui.monospace(format_source(&fund.source));
            ui.end_row();
        });
}

fn select_fund(
    fund: &Fund,
    selected: &mut SelectedInstrument,
    state: &mut EtfsState,
    index: usize,
) {
    state.table.select(index);
    if let Some(listing) = fund.listings.first() {
        selected.select_listing(fund.id.clone(), listing.id.clone());
    } else {
        selected.select_fund(fund.id.clone());
    }
}

fn listing_tickers(fund: &Fund) -> String {
    fund.listings
        .iter()
        .map(|listing| listing.ticker.as_str())
        .collect::<Vec<_>>()
        .join("/")
}

fn first_listing_ticker(fund: &Fund) -> &str {
    fund.listings
        .first()
        .map(|listing| listing.ticker.as_str())
        .unwrap_or("-")
}

fn plot_fund(fund: &Fund, kind: TimeSeriesKind) -> Option<PlotRequest> {
    let listing = fund.listings.first()?;
    Some(PlotRequest::new(
        AnalysisSubject::FundListing {
            fund_id: fund.id.clone(),
            listing_id: listing.id.clone(),
        },
        kind,
        format!("{} {}", listing.ticker, kind.as_str()),
    ))
}
