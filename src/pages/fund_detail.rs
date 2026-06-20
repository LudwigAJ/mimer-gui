use crate::app_model::DashboardSnapshot;
use crate::charts::PlotRequest;
use crate::compute::diff::{DiffStatus, mock_entity_diffs};
use crate::domain::{
    AnalysisSubject, Distribution, DocumentSnapshot, Fund, HoldingExposure, JobRun, Position,
};
use crate::format::{fmt_date_str, fmt_optional, fmt_status};
use crate::pages::{
    format_money, format_number, format_pct, format_source, header_cell, page_heading,
};
use crate::timeseries::{TimeSeries, TimeSeriesKind, find_series};
use eframe::egui;
use egui_extras::{Column, TableBuilder};
use egui_plot::{Line, Plot, PlotPoints};

#[derive(Clone, Debug)]
pub struct FundDetailState {
    pub tab: FundDetailTab,
}

impl Default for FundDetailState {
    fn default() -> Self {
        Self {
            tab: FundDetailTab::Overview,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FundDetailTab {
    Overview,
    Prices,
    Distributions,
    Holdings,
    Documents,
    Jobs,
    Diffs,
}

impl FundDetailTab {
    const ALL: [Self; 7] = [
        Self::Overview,
        Self::Prices,
        Self::Distributions,
        Self::Holdings,
        Self::Documents,
        Self::Jobs,
        Self::Diffs,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Prices => "Prices",
            Self::Distributions => "Distributions",
            Self::Holdings => "Holdings",
            Self::Documents => "Documents",
            Self::Jobs => "Jobs",
            Self::Diffs => "Changes",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FundDetailAction {
    Plot(PlotRequest),
}

pub fn render(
    ui: &mut egui::Ui,
    snapshot: &mut DashboardSnapshot,
    state: &mut FundDetailState,
) -> Option<FundDetailAction> {
    let selected_fund_id = snapshot.selected.fund_id.clone();
    let selected_listing_id = snapshot.selected.listing_id.clone();
    let mut next_listing = None::<(String, String)>;
    let mut action = None;

    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            page_heading(ui, "Fund Detail");

            let Some(fund_id) = selected_fund_id.as_deref() else {
                ui.label("No fund selected. Select a ticker from Portfolio, ETFs, Documents, Holdings, Alerts, or the command box.");
                ui.monospace("Examples: VUSA, select JEGP, goto ETFs");
                return;
            };

            let Some(fund) = snapshot.funds.iter().find(|fund| fund.id == fund_id) else {
                ui.colored_label(egui::Color32::RED, "Selected fund is not present in the snapshot.");
                return;
            };

            overview(ui, fund);
            ui.add_space(8.0);
            let content_width = ui.available_width();
            if content_width >= 1120.0 {
                let side_width = (content_width * 0.30).clamp(340.0, 480.0);
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(side_width, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            listings_table(ui, fund, selected_listing_id.as_deref(), &mut next_listing);
                            ui.add_space(8.0);
                            freshness_panel(ui, fund, snapshot);
                            ui.add_space(8.0);
                            compact_documents_panel(ui, &snapshot.documents, fund);
                        },
                    );
                    ui.separator();
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            tab_strip(ui, state);
                            ui.add_space(6.0);
                            action = tab_content(
                                ui,
                                state.tab,
                                fund,
                                selected_listing_id.as_deref(),
                                snapshot,
                            );
                        },
                    );
                });
            } else {
                listings_table(ui, fund, selected_listing_id.as_deref(), &mut next_listing);
                ui.add_space(8.0);
                freshness_panel(ui, fund, snapshot);
                ui.add_space(8.0);
                compact_documents_panel(ui, &snapshot.documents, fund);
                ui.separator();
                tab_strip(ui, state);
                ui.add_space(6.0);
                action = tab_content(ui, state.tab, fund, selected_listing_id.as_deref(), snapshot);
            }
        });

    if let Some((fund_id, listing_id)) = next_listing {
        snapshot.selected.select_listing(fund_id, listing_id);
    }

    action
}

fn tab_strip(ui: &mut egui::Ui, state: &mut FundDetailState) {
    ui.horizontal_wrapped(|ui| {
        for tab in FundDetailTab::ALL {
            ui.selectable_value(&mut state.tab, tab, tab.label());
        }
    });
}

fn tab_content(
    ui: &mut egui::Ui,
    tab: FundDetailTab,
    fund: &Fund,
    selected_listing_id: Option<&str>,
    snapshot: &DashboardSnapshot,
) -> Option<FundDetailAction> {
    match tab {
        FundDetailTab::Overview => {
            selected_listing_panel(ui, fund, selected_listing_id);
            ui.add_space(8.0);
            related_position(
                ui,
                &snapshot.positions,
                fund,
                &snapshot.portfolio_summary.base_currency,
            );
            None
        }
        FundDetailTab::Prices => {
            selected_listing_panel(ui, fund, selected_listing_id);
            ui.add_space(8.0);
            price_chart_panel(ui, fund, selected_listing_id, &snapshot.time_series)
        }
        FundDetailTab::Distributions => {
            related_distributions(ui, &snapshot.distributions, fund);
            selected_listing(fund, selected_listing_id).and_then(|listing| {
                if ui.button("Plot Distributions").clicked() {
                    Some(FundDetailAction::Plot(plot_request_for_listing(
                        fund,
                        listing,
                        TimeSeriesKind::Distribution,
                    )))
                } else {
                    None
                }
            })
        }
        FundDetailTab::Holdings => {
            related_holdings(ui, &snapshot.holdings, fund);
            None
        }
        FundDetailTab::Documents => {
            related_documents(ui, &snapshot.documents, fund);
            None
        }
        FundDetailTab::Jobs => {
            related_jobs(ui, &snapshot.job_runs);
            None
        }
        FundDetailTab::Diffs => {
            related_diffs(ui);
            None
        }
    }
}

fn overview(ui: &mut egui::Ui, fund: &Fund) {
    ui.label(egui::RichText::new("Reference data").strong());
    egui::Grid::new("fund_detail_overview")
        .num_columns(4)
        .min_col_width((ui.available_width() / 5.8).clamp(128.0, 220.0))
        .striped(true)
        .show(ui, |ui| {
            ui.label("Name");
            ui.label(&fund.name);
            ui.label("Provider");
            ui.label(&fund.provider);
            ui.end_row();

            ui.label("ISIN");
            ui.monospace(&fund.isin);
            ui.label("Domicile");
            ui.label(&fund.domicile);
            ui.end_row();

            ui.label("Strategy");
            ui.label(&fund.strategy);
            ui.label("Replication/type");
            ui.label(&fund.replication);
            ui.end_row();

            ui.label("OCF/TER");
            ui.label(format_pct(f64::from(fund.ocf_ter_pct)));
            ui.label("Distribution");
            ui.label(format!(
                "{} | {}",
                fund.distribution_frequency, fund.distribution_policy
            ));
            ui.end_row();

            ui.label("Base currency");
            ui.monospace(&fund.base_currency);
            ui.label("Status");
            ui.label(&fund.status);
            ui.end_row();

            ui.label("Last refreshed");
            ui.label(fmt_date_str(&fund.last_refreshed));
            ui.label("Fund ID");
            ui.monospace(&fund.id);
            ui.end_row();

            ui.label("Source");
            ui.monospace(format_source(&fund.source));
            ui.label("");
            ui.label("");
            ui.end_row();
        });
}

fn listings_table(
    ui: &mut egui::Ui,
    fund: &Fund,
    selected_listing_id: Option<&str>,
    next_listing: &mut Option<(String, String)>,
) {
    ui.label(egui::RichText::new("Listings").strong());
    TableBuilder::new(ui)
        .id_salt("fund_detail_listings")
        .striped(true)
        .resizable(true)
        .auto_shrink(false)
        .max_scroll_height(150.0)
        .column(Column::initial(76.0).at_least(60.0))
        .column(Column::initial(74.0).at_least(62.0))
        .column(Column::initial(66.0).at_least(54.0))
        .column(Column::initial(70.0).at_least(56.0))
        .column(Column::initial(180.0).at_least(120.0).clip(true))
        .column(Column::initial(90.0).at_least(76.0))
        .column(Column::initial(108.0).at_least(86.0))
        .column(Column::initial(130.0).at_least(100.0).clip(true))
        .column(Column::initial(108.0).at_least(86.0))
        .column(Column::initial(88.0).at_least(70.0))
        .column(Column::remainder().at_least(104.0))
        .header(18.0, |mut header| {
            for label in [
                "Ticker",
                "Exchange",
                "Ccy",
                "Unit",
                "Venue",
                "Last price",
                "Price date",
                "FIGI",
                "SEDOL",
                "Status",
                "Source",
            ] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for listing in &fund.listings {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        let is_selected = selected_listing_id == Some(listing.id.as_str());
                        if ui.selectable_label(is_selected, &listing.ticker).clicked() {
                            *next_listing = Some((fund.id.clone(), listing.id.clone()));
                        }
                    });
                    row.col(|ui| {
                        ui.monospace(&listing.exchange);
                    });
                    row.col(|ui| {
                        ui.monospace(&listing.currency);
                    });
                    row.col(|ui| {
                        ui.monospace(&listing.currency_unit);
                    });
                    row.col(|ui| {
                        ui.label(&listing.venue_name);
                    });
                    row.col(|ui| {
                        ui.label(format_money(&listing.currency, listing.last_price));
                    });
                    row.col(|ui| {
                        ui.label(fmt_date_str(&listing.last_price_date));
                    });
                    row.col(|ui| {
                        ui.monospace(fmt_optional(listing.figi.as_deref()));
                    });
                    row.col(|ui| {
                        ui.monospace(fmt_optional(listing.sedol.as_deref()));
                    });
                    row.col(|ui| {
                        ui.label(fmt_status(&listing.status));
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&listing.source));
                    });
                });
            }
        });
}

fn selected_listing_panel(ui: &mut egui::Ui, fund: &Fund, selected_listing_id: Option<&str>) {
    let Some(listing) = selected_listing_id
        .and_then(|id| fund.listings.iter().find(|listing| listing.id == id))
        .or_else(|| fund.listings.first())
    else {
        return;
    };

    ui.label(egui::RichText::new("Selected listing context").strong());
    egui::Grid::new("fund_detail_listing_context")
        .num_columns(4)
        .min_col_width((ui.available_width() / 5.2).clamp(112.0, 190.0))
        .striped(true)
        .show(ui, |ui| {
            ui.label("Ticker");
            ui.monospace(&listing.ticker);
            ui.label("Venue");
            ui.label(&listing.venue_name);
            ui.end_row();
            ui.label("Exchange");
            ui.monospace(&listing.exchange);
            ui.label("Listing ID");
            ui.monospace(&listing.id);
            ui.end_row();
        });
}

fn freshness_panel(ui: &mut egui::Ui, fund: &Fund, snapshot: &DashboardSnapshot) {
    ui.label(egui::RichText::new("Freshness").strong());
    let position = snapshot
        .positions
        .iter()
        .find(|position| position.fund_id == fund.id);

    egui::Grid::new("fund_detail_freshness")
        .num_columns(2)
        .min_col_width((ui.available_width() * 0.36).clamp(120.0, 190.0))
        .striped(true)
        .show(ui, |ui| {
            ui.label("Fund");
            ui.label(fmt_status(&fund.status));
            ui.end_row();
            ui.label("Source");
            ui.monospace(format_source(&fund.source));
            ui.end_row();
            ui.label("Position");
            ui.label(
                position
                    .map(|position| fmt_status(position.freshness.as_str()))
                    .unwrap_or_else(|| "-".to_owned()),
            );
            ui.end_row();
            ui.label("Last refreshed");
            ui.label(fmt_date_str(&fund.last_refreshed));
            ui.end_row();
        });
}

fn compact_documents_panel(ui: &mut egui::Ui, documents: &[DocumentSnapshot], fund: &Fund) {
    ui.label(egui::RichText::new("Documents").strong());
    for document in documents
        .iter()
        .filter(|document| document.fund_id == fund.id)
        .take(5)
    {
        ui.horizontal(|ui| {
            ui.monospace(&document.document_type);
            ui.label(fmt_status(&document.status));
        });
    }
}

fn related_position(ui: &mut egui::Ui, positions: &[Position], fund: &Fund, base_currency: &str) {
    ui.label(egui::RichText::new("Workspace position").strong());
    if let Some(position) = positions
        .iter()
        .find(|position| position.fund_id == fund.id)
    {
        egui::Grid::new("fund_detail_position")
            .num_columns(4)
            .min_col_width((ui.available_width() / 5.2).clamp(120.0, 200.0))
            .striped(true)
            .show(ui, |ui| {
                ui.label("Units");
                ui.monospace(format!("{:.2}", position.units));
                ui.label("Market value");
                ui.monospace(format_money(base_currency, position.market_value));
                ui.end_row();
                ui.label("Weight");
                ui.monospace(format_pct(position.portfolio_weight_pct));
                ui.label("Projected income");
                ui.monospace(format_money(base_currency, position.projected_income));
                ui.end_row();
                ui.label("Freshness");
                ui.label(fmt_status(position.freshness.as_str()));
                ui.label("Position ticker");
                ui.monospace(&position.ticker);
                ui.end_row();
            });
    } else {
        ui.label("No workspace position in mock data.");
    }
}

fn price_chart_panel(
    ui: &mut egui::Ui,
    fund: &Fund,
    selected_listing_id: Option<&str>,
    time_series: &[TimeSeries],
) -> Option<FundDetailAction> {
    let listing = selected_listing(fund, selected_listing_id)?;
    let mut action = None;

    ui.horizontal_wrapped(|ui| {
        if ui.button("Open in Charts").clicked() || ui.button("Plot Price").clicked() {
            action = Some(FundDetailAction::Plot(plot_request_for_listing(
                fund,
                listing,
                TimeSeriesKind::Price,
            )));
        }
        if ui.button("Plot NAV").clicked() {
            action = Some(FundDetailAction::Plot(plot_request_for_listing(
                fund,
                listing,
                TimeSeriesKind::Nav,
            )));
        }
        if ui.button("Plot NAV vs Price").clicked() {
            action = Some(FundDetailAction::Plot(
                plot_request_for_listing(fund, listing, TimeSeriesKind::Nav)
                    .with_overlay(TimeSeriesKind::Price),
            ));
        }
        if ui.button("Plot Distributions").clicked() {
            action = Some(FundDetailAction::Plot(plot_request_for_listing(
                fund,
                listing,
                TimeSeriesKind::Distribution,
            )));
        }
    });

    ui.add_space(6.0);
    inline_listing_plot(ui, fund, listing, time_series);
    ui.add_space(8.0);
    price_table(ui, fund);
    action
}

fn inline_listing_plot(
    ui: &mut egui::Ui,
    fund: &Fund,
    listing: &crate::domain::FundListing,
    time_series: &[TimeSeries],
) {
    let subject = listing_subject(fund, listing);
    ui.label(egui::RichText::new("Price / NAV chart").strong());
    let price = find_series(time_series, &subject, TimeSeriesKind::Price);
    let nav = find_series(time_series, &subject, TimeSeriesKind::Nav);

    if price.is_none() && nav.is_none() {
        ui.label("No mock price or NAV series for this listing.");
        return;
    }

    Plot::new("fund_detail_price_nav_plot")
        .width(ui.available_width())
        .height((ui.available_height() * 0.40).clamp(240.0, 380.0))
        .allow_scroll(false)
        .show(ui, |plot_ui| {
            if let Some(series) = price {
                plot_ui.line(series_line(series));
            }
            if let Some(series) = nav {
                plot_ui.line(series_line(series));
            }
        });

    if let Some(series) = price.or(nav) {
        compact_series_table(ui, "fund_detail_chart_data", series);
    }
}

fn price_table(ui: &mut egui::Ui, fund: &Fund) {
    ui.label(egui::RichText::new("Recent prices").strong());
    TableBuilder::new(ui)
        .id_salt("fund_detail_prices")
        .striped(true)
        .resizable(true)
        .max_scroll_height(160.0)
        .column(Column::initial(78.0).at_least(60.0))
        .column(Column::initial(90.0).at_least(70.0))
        .column(Column::initial(92.0).at_least(72.0))
        .column(Column::initial(112.0).at_least(90.0))
        .column(Column::remainder().at_least(104.0))
        .header(18.0, |mut header| {
            for label in ["Ticker", "Date", "Price", "Source", "Status"] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for listing in &fund.listings {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        ui.monospace(&listing.ticker);
                    });
                    row.col(|ui| {
                        ui.label(fmt_date_str(&listing.last_price_date));
                    });
                    row.col(|ui| {
                        ui.label(format_money(&listing.currency, listing.last_price));
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&listing.source));
                    });
                    row.col(|ui| {
                        ui.label(fmt_status(&listing.status));
                    });
                });
            }
        });
}

fn compact_series_table(ui: &mut egui::Ui, id: &str, series: &TimeSeries) {
    ui.label(egui::RichText::new("Chart data").strong());
    TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .resizable(true)
        .max_scroll_height(120.0)
        .column(Column::initial(94.0).at_least(74.0))
        .column(Column::initial(92.0).at_least(72.0))
        .column(Column::initial(90.0).at_least(70.0))
        .column(Column::remainder().at_least(100.0))
        .header(18.0, |mut header| {
            for label in ["Date", "Value", "Status", "Source"] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for point in series.points.iter().rev().take(6) {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        ui.label(&point.date);
                    });
                    row.col(|ui| {
                        ui.monospace(format_number(point.value, 4));
                    });
                    row.col(|ui| {
                        ui.label(&point.status);
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&point.source));
                    });
                });
            }
        });
}

fn series_line(series: &TimeSeries) -> Line<'_> {
    let points: PlotPoints<'_> = series
        .points
        .iter()
        .enumerate()
        .map(|(index, point)| [index as f64, point.value])
        .collect();
    Line::new(series.label.clone(), points)
}

fn selected_listing<'a>(
    fund: &'a Fund,
    selected_listing_id: Option<&str>,
) -> Option<&'a crate::domain::FundListing> {
    selected_listing_id
        .and_then(|id| fund.listings.iter().find(|listing| listing.id == id))
        .or_else(|| fund.listings.first())
}

fn plot_request_for_listing(
    fund: &Fund,
    listing: &crate::domain::FundListing,
    kind: TimeSeriesKind,
) -> PlotRequest {
    PlotRequest::new(
        listing_subject(fund, listing),
        kind,
        format!("{} {}", listing.ticker, kind.as_str()),
    )
}

fn listing_subject(fund: &Fund, listing: &crate::domain::FundListing) -> AnalysisSubject {
    AnalysisSubject::FundListing {
        fund_id: fund.id.clone(),
        listing_id: listing.id.clone(),
    }
}

fn related_distributions(ui: &mut egui::Ui, distributions: &[Distribution], fund: &Fund) {
    ui.label(egui::RichText::new("Recent distributions").strong());
    compact_distribution_table(
        ui,
        "fund_detail_distributions",
        &distributions
            .iter()
            .filter(|distribution| distribution.fund_id == fund.id)
            .collect::<Vec<_>>(),
    );
}

fn related_diffs(ui: &mut egui::Ui) {
    ui.label(egui::RichText::new("Field diffs").strong());
    TableBuilder::new(ui)
        .id_salt("fund_detail_diffs")
        .striped(true)
        .resizable(true)
        .max_scroll_height(220.0)
        .column(Column::initial(150.0).at_least(110.0))
        .column(Column::initial(180.0).at_least(130.0).clip(true))
        .column(Column::initial(180.0).at_least(130.0).clip(true))
        .column(Column::remainder().at_least(92.0))
        .header(18.0, |mut header| {
            for label in ["Field", "Left", "Right", "Status"] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for diff in mock_entity_diffs() {
                for field in diff.fields {
                    body.row(20.0, |mut row| {
                        row.col(|ui| {
                            ui.label(field.field_name);
                        });
                        row.col(|ui| {
                            ui.label(field.left_value.as_deref().unwrap_or("-"));
                        });
                        row.col(|ui| {
                            ui.label(field.right_value.as_deref().unwrap_or("-"));
                        });
                        row.col(|ui| {
                            ui.label(match field.status {
                                DiffStatus::Unchanged => "UNCHANGED",
                                DiffStatus::Added => "ADDED",
                                DiffStatus::Removed => "REMOVED",
                                DiffStatus::Changed => "CHANGED",
                            });
                        });
                    });
                }
            }
        });
}

fn related_holdings(ui: &mut egui::Ui, holdings: &[HoldingExposure], fund: &Fund) {
    ui.label(egui::RichText::new("Top look-through holdings").strong());
    let source_tickers = fund
        .listings
        .iter()
        .map(|listing| listing.ticker.as_str())
        .collect::<Vec<_>>();
    TableBuilder::new(ui)
        .id_salt("fund_detail_holdings")
        .striped(true)
        .resizable(true)
        .max_scroll_height(160.0)
        .column(Column::initial(180.0).at_least(130.0).clip(true))
        .column(Column::initial(80.0).at_least(64.0))
        .column(Column::initial(120.0).at_least(90.0))
        .column(Column::initial(120.0).at_least(90.0))
        .column(Column::initial(70.0).at_least(54.0))
        .column(Column::remainder().at_least(90.0))
        .header(18.0, |mut header| {
            for label in ["Company", "Ticker", "Country", "Sector", "Weight", "As-of"] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for holding in holdings
                .iter()
                .filter(|holding| source_tickers.contains(&holding.source_etf.as_str()))
                .take(8)
            {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        ui.label(&holding.company);
                    });
                    row.col(|ui| {
                        ui.monospace(&holding.ticker);
                    });
                    row.col(|ui| {
                        ui.label(&holding.country);
                    });
                    row.col(|ui| {
                        ui.label(&holding.sector);
                    });
                    row.col(|ui| {
                        ui.label(format_pct(holding.weight_pct));
                    });
                    row.col(|ui| {
                        ui.label(fmt_date_str(&holding.as_of_date));
                    });
                });
            }
        });
}

fn related_jobs(ui: &mut egui::Ui, job_runs: &[JobRun]) {
    ui.label(egui::RichText::new("Recent job context").strong());
    TableBuilder::new(ui)
        .id_salt("fund_detail_jobs")
        .striped(true)
        .resizable(true)
        .max_scroll_height(140.0)
        .column(Column::initial(92.0).at_least(72.0))
        .column(Column::initial(128.0).at_least(96.0).clip(true))
        .column(Column::initial(86.0).at_least(68.0))
        .column(Column::initial(128.0).at_least(104.0))
        .column(Column::remainder().at_least(160.0).clip(true))
        .header(18.0, |mut header| {
            for label in ["Type", "Source", "Status", "Started", "Message"] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for run in job_runs.iter().take(5) {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        ui.label(&run.job_type);
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&run.source));
                    });
                    row.col(|ui| {
                        ui.label(run.status.as_str());
                    });
                    row.col(|ui| {
                        ui.label(&run.started);
                    });
                    row.col(|ui| {
                        ui.label(&run.message);
                    });
                });
            }
        });
}

fn related_documents(ui: &mut egui::Ui, documents: &[DocumentSnapshot], fund: &Fund) {
    ui.label(egui::RichText::new("Documents").strong());
    TableBuilder::new(ui)
        .id_salt("fund_detail_documents")
        .striped(true)
        .resizable(true)
        .max_scroll_height(160.0)
        .column(Column::initial(126.0).at_least(96.0))
        .column(Column::initial(104.0).at_least(82.0))
        .column(Column::initial(94.0).at_least(74.0))
        .column(Column::initial(138.0).at_least(104.0).clip(true))
        .column(Column::remainder().at_least(120.0))
        .header(18.0, |mut header| {
            for label in ["Type", "Latest date", "Status", "Change", "Last checked"] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for document in documents
                .iter()
                .filter(|document| document.fund_id == fund.id)
            {
                body.row(20.0, |mut row| {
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
                        ui.label(fmt_date_str(&document.last_checked));
                    });
                });
            }
        });
}

fn compact_distribution_table(ui: &mut egui::Ui, id: &str, rows: &[&Distribution]) {
    TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .resizable(true)
        .max_scroll_height(140.0)
        .column(Column::initial(90.0).at_least(74.0))
        .column(Column::initial(104.0).at_least(86.0))
        .column(Column::initial(80.0).at_least(64.0))
        .column(Column::initial(88.0).at_least(70.0))
        .column(Column::remainder().at_least(100.0))
        .header(18.0, |mut header| {
            for label in ["Ex-date", "Payment", "Amount", "Status", "Source"] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for distribution in rows {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        ui.label(fmt_date_str(&distribution.ex_date));
                    });
                    row.col(|ui| {
                        ui.label(fmt_date_str(&distribution.payment_date));
                    });
                    row.col(|ui| {
                        ui.label(format_money(&distribution.currency, distribution.amount));
                    });
                    row.col(|ui| {
                        ui.label(&distribution.status);
                    });
                    row.col(|ui| {
                        ui.label(&distribution.source);
                    });
                });
            }
        });
}
