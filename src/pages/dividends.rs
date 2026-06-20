use crate::app_model::SelectedInstrument;
use crate::domain::{Distribution, Fund, PortfolioSummary};
use crate::pages::{format_money, format_source, header_cell, metric_cell, page_heading};
use eframe::egui;
use egui_extras::{Column, TableBuilder};

#[derive(Clone, Debug, Default)]
pub struct DividendsState {
    pub selected_row: Option<usize>,
}

pub fn render(
    ui: &mut egui::Ui,
    distributions: &[Distribution],
    summary: &PortfolioSummary,
    funds: &[Fund],
    selected: &mut SelectedInstrument,
    state: &mut DividendsState,
) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            page_heading(ui, "Dividends");
            projected_income(ui, summary);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| distribution_table(ui, distributions, funds, selected, state));
                ui.separator();
                ui.vertical(|ui| distribution_inspector(ui, distributions, summary, state));
            });
        });
}

fn projected_income(ui: &mut egui::Ui, summary: &PortfolioSummary) {
    ui.label(egui::RichText::new("Projected income").strong());
    egui::Grid::new("dividend_projection_grid")
        .num_columns(3)
        .striped(true)
        .show(ui, |ui| {
            metric_cell(
                ui,
                "Trailing 12 months",
                format_money(&summary.base_currency, summary.trailing_12m_income),
            );
            metric_cell(
                ui,
                "Projected annual",
                format_money(&summary.base_currency, summary.projected_annual_income),
            );
            metric_cell(
                ui,
                "Next 90 days",
                format_money(
                    &summary.base_currency,
                    summary.projected_annual_income * 0.26,
                ),
            );
            ui.end_row();
        });
}

fn distribution_table(
    ui: &mut egui::Ui,
    distributions: &[Distribution],
    funds: &[Fund],
    selected: &mut SelectedInstrument,
    state: &mut DividendsState,
) {
    ui.label(egui::RichText::new("Distribution history").strong());

    TableBuilder::new(ui)
        .id_salt("distribution_history_table")
        .striped(true)
        .resizable(true)
        .max_scroll_height(470.0)
        .column(Column::initial(72.0).at_least(60.0))
        .column(Column::initial(96.0).at_least(84.0))
        .column(Column::initial(110.0).at_least(96.0))
        .column(Column::initial(92.0).at_least(78.0))
        .column(Column::initial(72.0).at_least(60.0))
        .column(Column::initial(98.0).at_least(82.0))
        .column(Column::initial(126.0).at_least(100.0))
        .column(Column::remainder().at_least(120.0))
        .header(18.0, |mut header| {
            for label in [
                "ETF",
                "Ex-date",
                "Payment date",
                "Amount",
                "Currency",
                "Status",
                "Annualised",
                "Source",
            ] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for (index, distribution) in distributions.iter().enumerate() {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        let is_selected = state.selected_row == Some(index)
                            || selected.fund_id.as_deref() == Some(distribution.fund_id.as_str());
                        if ui
                            .selectable_label(is_selected, &distribution.ticker)
                            .on_hover_text(format!("fund_id: {}", distribution.fund_id))
                            .clicked()
                        {
                            state.selected_row = Some(index);
                            select_distribution_fund(funds, distribution, selected);
                        }
                    });
                    row.col(|ui| {
                        ui.label(&distribution.ex_date);
                    });
                    row.col(|ui| {
                        ui.label(&distribution.payment_date);
                    });
                    row.col(|ui| {
                        ui.label(format_money(&distribution.currency, distribution.amount));
                    });
                    row.col(|ui| {
                        ui.label(&distribution.currency);
                    });
                    row.col(|ui| {
                        ui.label(&distribution.status);
                    });
                    row.col(|ui| {
                        ui.label(format_money(
                            &distribution.currency,
                            distribution.amount * annualisation_factor(&distribution.status),
                        ));
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&distribution.source));
                    });
                });
            }
        });
}

fn distribution_inspector(
    ui: &mut egui::Ui,
    distributions: &[Distribution],
    summary: &PortfolioSummary,
    state: &DividendsState,
) {
    ui.set_min_width(260.0);
    ui.label(egui::RichText::new("Distribution inspect").strong());
    let Some(distribution) = state
        .selected_row
        .and_then(|index| distributions.get(index))
    else {
        ui.label("Selected distribution: -");
        ui.label("Click an ETF in the table.");
        return;
    };

    egui::Grid::new("dividend_inspector_grid")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            ui.label("ETF");
            ui.monospace(&distribution.ticker);
            ui.end_row();
            ui.label("Amount");
            ui.monospace(format_money(&distribution.currency, distribution.amount));
            ui.end_row();
            ui.label("Annualised");
            ui.monospace(format_money(
                &distribution.currency,
                distribution.amount * annualisation_factor(&distribution.status),
            ));
            ui.end_row();
            ui.label("Status");
            ui.label(&distribution.status);
            ui.end_row();
            ui.label("Source");
            ui.monospace(format_source(&distribution.source));
            ui.end_row();
            ui.label("Assumption");
            ui.label(if distribution.status.eq_ignore_ascii_case("estimated") {
                "monthly run-rate"
            } else {
                "quarterly run-rate"
            });
            ui.end_row();
            ui.label("Portfolio fwd income");
            ui.monospace(format_money(
                &summary.base_currency,
                summary.projected_annual_income,
            ));
            ui.end_row();
        });
}

fn select_distribution_fund(
    funds: &[Fund],
    distribution: &Distribution,
    selected: &mut SelectedInstrument,
) {
    let Some(fund) = funds.iter().find(|fund| fund.id == distribution.fund_id) else {
        selected.select_fund(distribution.fund_id.clone());
        return;
    };

    if let Some(listing) = fund
        .listings
        .iter()
        .find(|listing| listing.ticker == distribution.ticker)
        .or_else(|| fund.listings.first())
    {
        selected.select_listing(fund.id.clone(), listing.id.clone());
    } else {
        selected.select_fund(fund.id.clone());
    }
}

fn annualisation_factor(status: &str) -> f64 {
    if status.eq_ignore_ascii_case("estimated") {
        12.0
    } else {
        4.0
    }
}
