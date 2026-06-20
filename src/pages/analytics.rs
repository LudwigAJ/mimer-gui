use crate::app_model::DashboardSnapshot;
use crate::compute::portfolio::PositionOverride;
use crate::compute::{
    diagnostics as diagnostics_compute, explain, exposure as exposure_compute, nav,
    portfolio as portfolio_compute, regression,
};
use crate::pages::{
    format_money, format_number, format_pct, header_cell, metric_cell, page_heading,
};
use eframe::egui;
use egui_extras::{Column, TableBuilder};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnalyticsAction {
    ClearRowOverrides { listing_id: String },
}

pub fn render(
    ui: &mut egui::Ui,
    snapshot: &DashboardSnapshot,
    overrides: &[PositionOverride],
) -> Option<AnalyticsAction> {
    let mut action = None;
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            page_heading(ui, "Analytics | Diagnostics | SRC: derived/mock");

            portfolio_checks(ui, snapshot);
            ui.add_space(8.0);
            diagnostics_panel(ui, snapshot, overrides);
            ui.add_space(8.0);
            override_panel(ui, snapshot, overrides, &mut action);
            ui.add_space(8.0);
            nav_stub(ui, snapshot);
            ui.add_space(8.0);
            exposure_checks(ui, snapshot);
            ui.add_space(8.0);
            risk_and_concentration(ui, snapshot);
            ui.add_space(8.0);
            regression_table(ui);
            ui.add_space(8.0);
            pnl_explain_placeholder(ui, snapshot);
            ui.add_space(8.0);
            projection_placeholder(ui, snapshot);
            ui.add_space(8.0);
            explain_panel(ui, snapshot, overrides);
        });

    action
}

fn portfolio_checks(ui: &mut egui::Ui, snapshot: &DashboardSnapshot) {
    let computed = portfolio_compute::calculate_summary(
        &snapshot.positions,
        &snapshot.portfolio_summary.base_currency,
    );
    let income_yield = portfolio_compute::projected_income_yield(&snapshot.portfolio_summary);
    let value_delta = computed.total_value - snapshot.portfolio_summary.total_value;
    let income_delta =
        computed.projected_annual_income - snapshot.portfolio_summary.projected_annual_income;

    ui.label(egui::RichText::new("Portfolio compute checks").strong());
    egui::Grid::new("analytics_portfolio_checks")
        .num_columns(4)
        .striped(true)
        .show(ui, |ui| {
            metric_cell(
                ui,
                "Snapshot value",
                format_money(
                    &snapshot.portfolio_summary.base_currency,
                    snapshot.portfolio_summary.total_value,
                ),
            );
            metric_cell(
                ui,
                "Computed value",
                format_money(&computed.base_currency, computed.total_value),
            );
            metric_cell(
                ui,
                "Value delta",
                format_money(&computed.base_currency, value_delta),
            );
            metric_cell(ui, "Projected income yield", format_pct(income_yield));
            ui.end_row();

            metric_cell(
                ui,
                "Snapshot income",
                format_money(
                    &snapshot.portfolio_summary.base_currency,
                    snapshot.portfolio_summary.projected_annual_income,
                ),
            );
            metric_cell(
                ui,
                "Computed income",
                format_money(&computed.base_currency, computed.projected_annual_income),
            );
            metric_cell(
                ui,
                "Income delta",
                format_money(&computed.base_currency, income_delta),
            );
            metric_cell(
                ui,
                "Stale warnings",
                computed.stale_warning_count.to_string(),
            );
            ui.end_row();
        });
}

fn nav_stub(ui: &mut egui::Ui, snapshot: &DashboardSnapshot) {
    let gross_assets = snapshot.portfolio_summary.total_value * 1.003;
    let liabilities = snapshot.portfolio_summary.total_value * 0.003;
    let shares_outstanding = 1_000_000.0;
    let estimate = nav::estimate_nav(gross_assets, liabilities, shares_outstanding);

    ui.label(egui::RichText::new("NAV/re-pricing stub").strong());
    egui::Grid::new("analytics_nav_stub")
        .num_columns(4)
        .striped(true)
        .show(ui, |ui| {
            metric_cell(
                ui,
                "Gross assets",
                format_money(
                    &snapshot.portfolio_summary.base_currency,
                    estimate.gross_assets,
                ),
            );
            metric_cell(
                ui,
                "Liabilities",
                format_money(
                    &snapshot.portfolio_summary.base_currency,
                    estimate.liabilities,
                ),
            );
            metric_cell(
                ui,
                "Shares out",
                format_number(estimate.shares_outstanding, 0),
            );
            metric_cell(
                ui,
                "NAV/share",
                format_money(
                    &snapshot.portfolio_summary.base_currency,
                    estimate.nav_per_share,
                ),
            );
            ui.end_row();
        });
}

fn exposure_checks(ui: &mut egui::Ui, snapshot: &DashboardSnapshot) {
    let countries = exposure_compute::aggregate_by_country(&snapshot.holdings);
    let sectors = exposure_compute::aggregate_by_sector(&snapshot.holdings);

    ui.label(egui::RichText::new("Exposure aggregation checks").strong());
    ui.horizontal(|ui| {
        compact_exposure_table(ui, "analytics_country_check", "By country", &countries);
        ui.separator();
        compact_exposure_table(ui, "analytics_sector_check", "By sector", &sectors);
    });
}

fn compact_exposure_table(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    rows: &[crate::domain::ExposureSlice],
) {
    ui.vertical(|ui| {
        ui.label(title);
        TableBuilder::new(ui)
            .id_salt(id)
            .striped(true)
            .resizable(true)
            .max_scroll_height(160.0)
            .column(Column::initial(180.0).at_least(120.0).clip(true))
            .column(Column::initial(84.0).at_least(68.0))
            .header(18.0, |mut header| {
                header.col(|ui| header_cell(ui, "Bucket"));
                header.col(|ui| header_cell(ui, "Weight"));
            })
            .body(|mut body| {
                for row in rows.iter().take(5) {
                    body.row(20.0, |mut table_row| {
                        table_row.col(|ui| {
                            ui.label(&row.label);
                        });
                        table_row.col(|ui| {
                            ui.label(format_pct(row.value_pct));
                        });
                    });
                }
            });
    });
}

fn regression_table(ui: &mut egui::Ui) {
    let rows = regression::mock_regressions();
    ui.label(egui::RichText::new("Regression diagnostics").strong());
    TableBuilder::new(ui)
        .id_salt("analytics_regression_table")
        .striped(true)
        .resizable(true)
        .max_scroll_height(180.0)
        .column(Column::initial(80.0).at_least(64.0))
        .column(Column::initial(120.0).at_least(90.0))
        .column(Column::initial(80.0).at_least(64.0))
        .column(Column::initial(80.0).at_least(64.0))
        .column(Column::initial(86.0).at_least(70.0))
        .column(Column::initial(110.0).at_least(90.0))
        .column(Column::remainder().at_least(90.0))
        .header(18.0, |mut header| {
            for label in [
                "Target", "Factor", "Beta", "t-stat", "R2", "Window", "Status",
            ] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for row in &rows {
                body.row(20.0, |mut table_row| {
                    table_row.col(|ui| {
                        ui.monospace(&row.target);
                    });
                    table_row.col(|ui| {
                        ui.label(&row.factor);
                    });
                    table_row.col(|ui| {
                        ui.label(format_number(row.beta, 2));
                    });
                    table_row.col(|ui| {
                        ui.label(format_number(row.t_stat, 1));
                    });
                    table_row.col(|ui| {
                        ui.label(format_pct(row.r_squared * 100.0));
                    });
                    table_row.col(|ui| {
                        ui.label(&row.window);
                    });
                    table_row.col(|ui| {
                        ui.label(&row.status);
                    });
                });
            }
        });
}

fn diagnostics_panel(
    ui: &mut egui::Ui,
    snapshot: &DashboardSnapshot,
    overrides: &[PositionOverride],
) {
    let diagnostics = diagnostics_compute::aggregate_diagnostics(
        &snapshot.positions,
        &snapshot.funds,
        &snapshot.distributions,
        &snapshot.documents,
        &snapshot.job_runs,
        &snapshot.alerts,
        overrides,
    );

    ui.label(egui::RichText::new("Diagnostics").strong());
    egui::Grid::new("analytics_diagnostics_grid")
        .num_columns(5)
        .striped(true)
        .show(ui, |ui| {
            metric_cell(ui, "Fresh", diagnostics.fresh_rows.to_string());
            metric_cell(ui, "Stale", diagnostics.stale_rows.to_string());
            metric_cell(ui, "Missing", diagnostics.missing_rows.to_string());
            metric_cell(ui, "Suspicious", diagnostics.suspicious_rows.to_string());
            metric_cell(ui, "Manual", diagnostics.manual_overrides.to_string());
            ui.end_row();
            metric_cell(
                ui,
                "EST/DERIVED",
                diagnostics.estimated_or_derived_values.to_string(),
            );
            metric_cell(ui, "Failed jobs", diagnostics.failed_jobs.to_string());
            metric_cell(ui, "AMBIG", diagnostics.ambiguous_instruments.to_string());
            metric_cell(ui, "MOCK/SEED", diagnostics.mock_or_seed_rows.to_string());
            metric_cell(ui, "CONFLICT", diagnostics.source_conflicts.to_string());
            ui.end_row();
        });
}

fn override_panel(
    ui: &mut egui::Ui,
    snapshot: &DashboardSnapshot,
    overrides: &[PositionOverride],
    action: &mut Option<AnalyticsAction>,
) {
    ui.label(egui::RichText::new("Overrides").strong());
    if overrides.is_empty() {
        ui.monospace("No overrides. Edit a Portfolio cell to create a local manual override.");
        return;
    }

    TableBuilder::new(ui)
        .id_salt("analytics_override_table")
        .striped(true)
        .resizable(true)
        .max_scroll_height(180.0)
        .column(Column::initial(92.0).at_least(72.0))
        .column(Column::initial(120.0).at_least(90.0))
        .column(Column::initial(110.0).at_least(86.0))
        .column(Column::initial(110.0).at_least(86.0))
        .column(Column::initial(190.0).at_least(130.0).clip(true))
        .column(Column::remainder().at_least(80.0))
        .header(18.0, |mut header| {
            for label in [
                "Entity", "Field", "Original", "Override", "Affects", "Clear",
            ] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for position_override in overrides {
                let position = snapshot
                    .positions
                    .iter()
                    .find(|position| position.listing_id == position_override.listing_id);
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        ui.monospace(
                            position
                                .map(|position| position.ticker.as_str())
                                .unwrap_or(position_override.listing_id.as_str()),
                        );
                    });
                    row.col(|ui| {
                        ui.label(position_override.field.as_str());
                    });
                    row.col(|ui| {
                        ui.monospace("seed");
                    });
                    row.col(|ui| {
                        ui.monospace(format_number(position_override.value, 4));
                    });
                    row.col(|ui| {
                        ui.label(override_affects(position_override.field));
                    });
                    row.col(|ui| {
                        if ui.small_button("Clear").clicked() {
                            *action = Some(AnalyticsAction::ClearRowOverrides {
                                listing_id: position_override.listing_id.clone(),
                            });
                        }
                    });
                });
            }
        });
}

fn override_affects(field: crate::compute::portfolio::PositionOverrideField) -> &'static str {
    match field {
        crate::compute::portfolio::PositionOverrideField::Units
        | crate::compute::portfolio::PositionOverrideField::Price => "market value, weight, income",
        crate::compute::portfolio::PositionOverrideField::TrailingYieldPct => "projected income",
    }
}

fn risk_and_concentration(ui: &mut egui::Ui, snapshot: &DashboardSnapshot) {
    let top_weight = snapshot
        .positions
        .iter()
        .map(|position| position.portfolio_weight_pct)
        .fold(0.0, f64::max);
    let top_3_weight = snapshot
        .positions
        .iter()
        .take(3)
        .map(|position| position.portfolio_weight_pct)
        .sum::<f64>();
    let stale_inputs = snapshot.portfolio_summary.stale_warning_count;

    ui.label(egui::RichText::new("Risk/return and concentration placeholders").strong());
    egui::Grid::new("analytics_concentration")
        .num_columns(4)
        .striped(true)
        .show(ui, |ui| {
            metric_cell(ui, "Top position", format_pct(top_weight));
            metric_cell(ui, "Top 3 positions", format_pct(top_3_weight));
            metric_cell(ui, "Mock volatility", format_pct(12.8));
            metric_cell(ui, "Stale inputs", stale_inputs.to_string());
            ui.end_row();

            metric_cell(ui, "Mock Sharpe", format_number(0.74, 2));
            metric_cell(ui, "Mock max drawdown", format_pct(-18.4));
            metric_cell(ui, "Income concentration", format_pct(45.7));
            metric_cell(ui, "Status", "MOCK");
            ui.end_row();
        });
}

fn explain_panel(ui: &mut egui::Ui, snapshot: &DashboardSnapshot, overrides: &[PositionOverride]) {
    ui.label(egui::RichText::new("Explain this number").strong());
    let selected_position = snapshot
        .selected
        .listing_id
        .as_deref()
        .and_then(|listing_id| {
            snapshot
                .positions
                .iter()
                .find(|position| position.listing_id == listing_id)
        });

    let Some(position) = selected_position.or_else(|| snapshot.positions.first()) else {
        ui.label("No position available for dependency tracing.");
        return;
    };

    let manual_count = overrides
        .iter()
        .filter(|position_override| position_override.listing_id == position.listing_id)
        .count();
    let trace = explain::market_value_trace(
        position,
        &snapshot.portfolio_summary.base_currency,
        manual_count,
    );
    ui.monospace(format!(
        "{} = {}",
        trace.label,
        format_money(&trace.unit, trace.value)
    ));
    for note in &trace.notes {
        ui.label(note);
    }

    TableBuilder::new(ui)
        .id_salt("analytics_dependency_trace")
        .striped(true)
        .resizable(true)
        .max_scroll_height(120.0)
        .column(Column::initial(110.0).at_least(84.0))
        .column(Column::initial(160.0).at_least(120.0).clip(true))
        .column(Column::initial(110.0).at_least(84.0))
        .column(Column::initial(120.0).at_least(90.0))
        .column(Column::remainder().at_least(90.0))
        .header(18.0, |mut header| {
            for label in ["Entity", "Field", "Value used", "Source", "Status"] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for dependency in &trace.dependencies {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        ui.monospace(&dependency.entity_type);
                    });
                    row.col(|ui| {
                        ui.label(&dependency.field_name);
                    });
                    row.col(|ui| {
                        ui.monospace(&dependency.value_used);
                    });
                    row.col(|ui| {
                        ui.monospace(&dependency.source);
                    });
                    row.col(|ui| {
                        ui.label(&dependency.status);
                    });
                });
            }
        });
}

fn pnl_explain_placeholder(ui: &mut egui::Ui, snapshot: &DashboardSnapshot) {
    ui.label(egui::RichText::new("PnL Explain").strong());
    egui::Grid::new("analytics_pnl_explain")
        .num_columns(4)
        .striped(true)
        .show(ui, |ui| {
            metric_cell(
                ui,
                "Mock total change",
                format_money(
                    &snapshot.portfolio_summary.base_currency,
                    snapshot.portfolio_summary.daily_change,
                ),
            );
            metric_cell(ui, "Price move", format_pct(62.0));
            metric_cell(ui, "FX", format_pct(8.0));
            metric_cell(ui, "Distributions", format_pct(30.0));
            ui.end_row();
            metric_cell(ui, "Status", "MOCK");
            metric_cell(ui, "Inputs", "effective positions");
            metric_cell(
                ui,
                "Missing/stale",
                snapshot.portfolio_summary.stale_warning_count.to_string(),
            );
            metric_cell(ui, "Next", "engine placeholder");
            ui.end_row();
        });
}

fn projection_placeholder(ui: &mut egui::Ui, snapshot: &DashboardSnapshot) {
    ui.label(egui::RichText::new("Projection / What-if").strong());
    egui::Grid::new("analytics_projection")
        .num_columns(4)
        .striped(true)
        .show(ui, |ui| {
            metric_cell(ui, "Scenario", "ETF price +5%");
            metric_cell(
                ui,
                "Value impact",
                format_money(
                    &snapshot.portfolio_summary.base_currency,
                    snapshot.portfolio_summary.total_value * 0.05,
                ),
            );
            metric_cell(ui, "Income shock", "yield unchanged");
            metric_cell(ui, "Status", "MOCK");
            ui.end_row();
            metric_cell(ui, "Scenario", "Distribution -10%");
            metric_cell(
                ui,
                "Income impact",
                format_money(
                    &snapshot.portfolio_summary.base_currency,
                    -snapshot.portfolio_summary.projected_annual_income * 0.10,
                ),
            );
            metric_cell(ui, "FX shock", "not applied");
            metric_cell(ui, "Inputs", "effective data");
            ui.end_row();
        });
}
