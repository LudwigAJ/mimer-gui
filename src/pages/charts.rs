use crate::app_model::DashboardSnapshot;
use crate::charts::{
    ChartPanelState, ChartSeriesPreset, PlotRange, PlotRequest, build_plot_request,
};
use crate::domain::AnalysisSubject;
use crate::pages::{format_number, format_source, page_heading};
use crate::source::{
    DataKind, SourceSelection, mock_available_sources_for, resolve_source_selection,
};
use crate::table_state::{SortSpec, TableState};
use crate::timeseries::{TimeSeries, TimeSeriesKind, TimeSeriesPoint, find_series};
use crate::ui::grid_helpers::{KvRow, kv_grid};
use eframe::egui;
use egui_extras::{Column, TableBuilder};
use egui_plot::{Line, Plot, PlotPoints};
use std::cmp::Ordering;

const COL_DATE: &str = "date";
const COL_SERIES: &str = "series";
const COL_VALUE: &str = "value";
const COL_SOURCE: &str = "source";
const COL_STATUS: &str = "status";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChartPageAction {
    OpenSubject {
        subject: AnalysisSubject,
        label: String,
    },
    Feedback(String),
}

#[derive(Clone, Debug)]
struct SubjectChoice {
    key: String,
    label: String,
    short_label: String,
    subject: AnalysisSubject,
}

pub fn render(
    ui: &mut egui::Ui,
    state: &mut ChartPanelState,
    snapshot: &DashboardSnapshot,
) -> Option<ChartPageAction> {
    ensure_default_plot(state, snapshot);
    let mut action = None;

    let stale_count = snapshot.portfolio_summary.stale_warning_count;
    page_heading(
        ui,
        &format!(
            "Charts | WS: {} | {} | {} stale | {}",
            snapshot.workspace.name,
            snapshot.portfolio_summary.base_currency,
            stale_count,
            format_source("mock")
        ),
    );
    controls(ui, state, snapshot, &mut action);
    recent_plots(ui, state);
    ui.add_space(6.0);

    let Some(request) = state.active_plot.clone() else {
        ui.monospace("No plot loaded. Try: plot portfolio");
        return action;
    };

    plot_workspace(ui, state, &request, snapshot, &mut action);

    action
}

fn ensure_default_plot(state: &mut ChartPanelState, snapshot: &DashboardSnapshot) {
    if state.active_plot.is_some() {
        return;
    }

    state.set_plot(PlotRequest::new(
        AnalysisSubject::WorkspacePortfolio(snapshot.workspace.id.clone()),
        TimeSeriesKind::PortfolioValue,
        format!("{} value", snapshot.workspace.name),
    ));
}

fn controls(
    ui: &mut egui::Ui,
    state: &mut ChartPanelState,
    snapshot: &DashboardSnapshot,
    action: &mut Option<ChartPageAction>,
) {
    let subject_choices = subject_choices(snapshot);
    let active_request = state.active_plot.clone();
    let mut pending_plot = None;

    ui.horizontal_wrapped(|ui| {
        if let Some(request) = active_request.as_ref() {
            let current_subject_key = subject_key(&request.subject);
            let mut selected_subject_key = current_subject_key.clone();
            ui.label("Subject");
            egui::ComboBox::from_id_salt("charts_subject_picker")
                .selected_text(subject_label(snapshot, &request.subject))
                .show_ui(ui, |ui| {
                    for choice in &subject_choices {
                        ui.selectable_value(
                            &mut selected_subject_key,
                            choice.key.clone(),
                            choice.label.as_str(),
                        );
                    }
                });
            if selected_subject_key != current_subject_key
                && let Some(choice) = subject_choices
                    .iter()
                    .find(|choice| choice.key == selected_subject_key)
            {
                let preset = ChartSeriesPreset::from_request(request);
                pending_plot = Some(build_plot_request(
                    choice.subject.clone(),
                    choice.short_label.clone(),
                    preset,
                ));
            }

            ui.label("Series");
            let current_preset = ChartSeriesPreset::from_request(request);
            let mut selected_preset = current_preset;
            egui::ComboBox::from_id_salt("charts_series_preset")
                .selected_text(current_preset.label())
                .show_ui(ui, |ui| {
                    for preset in ChartSeriesPreset::ALL {
                        ui.selectable_value(&mut selected_preset, preset, preset.label());
                    }
                });
            if selected_preset != current_preset {
                let mut next = request.clone();
                next.series_kind = selected_preset.primary_kind();
                next.overlay_series_kinds = selected_preset.overlay_kinds();
                next.label = format!(
                    "{} {}",
                    subject_label(snapshot, &next.subject),
                    selected_preset.label()
                );
                pending_plot = Some(next);
            }

            source_selector(ui, state, request, snapshot);
        }

        ui.label("Range");
        egui::ComboBox::from_id_salt("charts_range")
            .selected_text(state.selected_range.as_str())
            .show_ui(ui, |ui| {
                for range in PlotRange::ALL {
                    ui.selectable_value(&mut state.selected_range, range, range.as_str());
                }
            });
        ui.checkbox(&mut state.show_table, "Table");

        if ui.button("Portfolio Value").clicked() {
            pending_plot = Some(PlotRequest::new(
                AnalysisSubject::WorkspacePortfolio(snapshot.workspace.id.clone()),
                TimeSeriesKind::PortfolioValue,
                format!("{} value", snapshot.workspace.name),
            ));
        }
        if let Some(request) = crate::charts::plot_request_from_selected(
            &snapshot.selected,
            TimeSeriesKind::Price,
            "Selected Price",
        ) && ui.button("Selected Price").clicked()
        {
            pending_plot = Some(request);
        }
    });

    ui.horizontal_wrapped(|ui| {
        let can_act = state.active_plot.is_some();
        if ui
            .add_enabled(can_act, egui::Button::new("Open Subject"))
            .clicked()
            && let Some(request) = state.active_plot.as_ref()
        {
            *action = Some(ChartPageAction::OpenSubject {
                subject: request.subject.clone(),
                label: subject_label(snapshot, &request.subject),
            });
        }

        overlay_picker(ui, state, &subject_choices);

        if ui
            .add_enabled(can_act, egui::Button::new("Add Overlay"))
            .clicked()
            && let Some(choice) = subject_choices
                .iter()
                .find(|choice| choice.key == state.overlay_subject_key)
        {
            let added = state.add_comparison_subject(choice.subject.clone());
            let message = if added {
                format!("CMD: overlay {}", choice.short_label)
            } else {
                "CMD: overlay already present".to_owned()
            };
            *action = Some(ChartPageAction::Feedback(message));
        }
        if ui
            .add_enabled(can_act, egui::Button::new("Clear Overlays"))
            .clicked()
            && state.clear_overlays()
        {
            *action = Some(ChartPageAction::Feedback(
                "CMD: cleared overlays".to_owned(),
            ));
        }
        if ui
            .add_enabled(can_act, egui::Button::new("Explain Series"))
            .clicked()
            && let Some(request) = state.active_plot.as_ref()
        {
            *action = Some(ChartPageAction::Feedback(format!(
                "MOCK explain {} | source/status shown in chart table",
                request.label
            )));
        }
        if ui
            .add_enabled(can_act, egui::Button::new("Copy Label"))
            .clicked()
            && let Some(request) = state.active_plot.as_ref()
        {
            ui.copy_text(request.label.clone());
            *action = Some(ChartPageAction::Feedback(format!(
                "CMD: copied {}",
                request.label
            )));
        }
        if ui.button("Reset Plot").clicked() {
            pending_plot = Some(PlotRequest::new(
                AnalysisSubject::WorkspacePortfolio(snapshot.workspace.id.clone()),
                TimeSeriesKind::PortfolioValue,
                format!("{} value", snapshot.workspace.name),
            ));
        }
    });

    if let Some(request) = pending_plot {
        state.set_plot(request);
    }
    state.sync_options();
}

fn overlay_picker(ui: &mut egui::Ui, state: &mut ChartPanelState, choices: &[SubjectChoice]) {
    if state.overlay_subject_key.is_empty()
        && let Some(choice) = choices.first()
    {
        state.overlay_subject_key = choice.key.clone();
    }

    ui.label("Overlay");
    egui::ComboBox::from_id_salt("charts_overlay_subject_picker")
        .selected_text(
            choices
                .iter()
                .find(|choice| choice.key == state.overlay_subject_key)
                .map(|choice| choice.short_label.as_str())
                .unwrap_or("-"),
        )
        .show_ui(ui, |ui| {
            for choice in choices {
                ui.selectable_value(
                    &mut state.overlay_subject_key,
                    choice.key.clone(),
                    choice.label.as_str(),
                );
            }
        });
}

fn source_selector(
    ui: &mut egui::Ui,
    state: &mut ChartPanelState,
    request: &PlotRequest,
    snapshot: &DashboardSnapshot,
) {
    let kind = data_kind_for_series(request.series_kind);
    let (mut available_sources, canonical_fallback) =
        mock_available_sources_for(&request.subject, kind);
    available_sources.extend(available_sources_for_request(
        request,
        &snapshot.time_series,
    ));
    available_sources.sort();
    available_sources.dedup();
    let canonical = plot_series_for_request(request, &snapshot.time_series)
        .first()
        .map(|series| series.source.as_str())
        .or(Some(canonical_fallback));
    let resolution =
        resolve_source_selection(&available_sources, &state.source_selection, canonical);

    ui.label("Source");
    if resolution.available_sources.len() <= 1 {
        ui.monospace(resolution.effective_label())
            .on_hover_text(resolution.tooltip(kind))
            .on_hover_cursor(egui::CursorIcon::Help);
    } else {
        egui::ComboBox::from_id_salt("charts_source_selection")
            .selected_text(state.source_selection.label())
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut state.source_selection,
                    SourceSelection::Canonical,
                    "Canonical",
                );
                for source in &resolution.available_sources {
                    ui.selectable_value(
                        &mut state.source_selection,
                        SourceSelection::Specific(source.clone()),
                        format_source(source),
                    );
                }
            });
        ui.monospace(resolution.effective_label())
            .on_hover_text(resolution.tooltip(kind))
            .on_hover_cursor(egui::CursorIcon::Help);
    }
}

fn recent_plots(ui: &mut egui::Ui, state: &mut ChartPanelState) {
    if state.recent_plots.is_empty() {
        return;
    }

    let recent = state.recent_plots.clone();
    ui.horizontal_wrapped(|ui| {
        ui.label("Recent");
        for (index, request) in recent.iter().take(6).enumerate() {
            if ui
                .small_button(compact_plot_label(&request.label))
                .clicked()
            {
                state.select_recent(index);
            }
        }
    });
}

fn compact_plot_label(label: &str) -> String {
    if label.len() > 28 {
        format!("{}...", &label[..25])
    } else {
        label.to_owned()
    }
}

fn plot_workspace(
    ui: &mut egui::Ui,
    state: &mut ChartPanelState,
    request: &PlotRequest,
    snapshot: &DashboardSnapshot,
    action: &mut Option<ChartPageAction>,
) {
    let available = ui.available_size_before_wrap();
    let table_height = if request.options.show_table {
        (available.y * 0.32).clamp(150.0, 260.0)
    } else {
        0.0
    };
    let plot_height = (available.y - table_height - 22.0).max(260.0);

    if ui.available_width() >= 980.0 {
        ui.horizontal(|ui| {
            let metadata_width = 292.0;
            let plot_width = (ui.available_width() - metadata_width - 12.0).max(420.0);
            ui.allocate_ui(egui::vec2(plot_width, plot_height), |ui| {
                plot_area(
                    ui,
                    state,
                    request,
                    &snapshot.time_series,
                    plot_height,
                    action,
                );
            });
            ui.separator();
            ui.allocate_ui(egui::vec2(metadata_width, plot_height), |ui| {
                plot_metadata(ui, state, request, snapshot);
            });
        });
    } else {
        plot_area(
            ui,
            state,
            request,
            &snapshot.time_series,
            plot_height,
            action,
        );
        ui.add_space(6.0);
        plot_metadata(ui, state, request, snapshot);
    }

    if request.options.show_table {
        ui.add_space(6.0);
        let series = plot_series_for_request(request, &snapshot.time_series);
        if series.is_empty() {
            ui.monospace("No chart data. Try: plot portfolio");
        } else {
            series_table(
                ui,
                "charts_series_table",
                &series,
                request.options.range,
                table_height,
                &mut state.data_table,
            );
        }
    }
}

fn plot_area(
    ui: &mut egui::Ui,
    state: &mut ChartPanelState,
    request: &PlotRequest,
    all_series: &[TimeSeries],
    plot_height: f32,
    action: &mut Option<ChartPageAction>,
) {
    ui.label(egui::RichText::new(&request.label).strong());
    let series = plot_series_for_request(request, all_series);
    let Some(primary) = series.first() else {
        ui.monospace(format!(
            "No mock {} series exists for this subject.",
            request.series_kind.as_str()
        ));
        return;
    };

    ui.monospace(format!(
        "Series: {} | {} | Status: {} | Points: {}",
        primary.label,
        format_source(&primary.source),
        primary.status,
        visible_points(primary, request.options.range).len()
    ));
    if has_mixed_units(&series) {
        ui.colored_label(
            egui::Color32::from_rgb(220, 176, 82),
            "WARN: mixed units on one mock axis",
        );
    }

    let plot_response = Plot::new("charts_active_plot")
        .width(ui.available_width())
        .height(plot_height)
        .allow_scroll(false)
        .show(ui, |plot_ui| {
            for series in &series {
                plot_ui.line(line_from_series(series, request.options.range));
            }
        });
    let response = plot_response
        .response
        .on_hover_cursor(egui::CursorIcon::Crosshair)
        .on_hover_text("Chart area. Right-click for series actions.");
    response.context_menu(|ui| {
        if ui.button("Clear Overlays").clicked() {
            if state.clear_overlays() {
                *action = Some(ChartPageAction::Feedback(
                    "CMD: cleared overlays".to_owned(),
                ));
            }
            ui.close();
        }
        if ui.button("Explain Series").clicked() {
            *action = Some(ChartPageAction::Feedback(format!(
                "MOCK explain {} | source/status in data table",
                request.label
            )));
            ui.close();
        }
        if ui.button("Reset Plot").clicked() {
            *action = Some(ChartPageAction::Feedback(
                "CMD: use Reset Plot control".to_owned(),
            ));
            ui.close();
        }
        if ui.button("Open Subject").clicked() {
            *action = Some(ChartPageAction::OpenSubject {
                subject: request.subject.clone(),
                label: request.label.clone(),
            });
            ui.close();
        }
        if ui.button("Copy Series Label").clicked() {
            ui.copy_text(request.label.clone());
            *action = Some(ChartPageAction::Feedback(format!(
                "COPIED: {}",
                request.label
            )));
            ui.close();
        }
    });
}

fn line_from_series(series: &TimeSeries, range: PlotRange) -> Line<'_> {
    let points: PlotPoints<'_> = visible_points(series, range)
        .iter()
        .enumerate()
        .map(|(index, point)| [index as f64, point.value])
        .collect();
    Line::new(series.label.clone(), points)
}

fn plot_metadata(
    ui: &mut egui::Ui,
    state: &ChartPanelState,
    request: &PlotRequest,
    snapshot: &DashboardSnapshot,
) {
    ui.set_min_width(260.0);
    ui.label(egui::RichText::new("Selected").strong());
    let subject = subject_label(snapshot, &request.subject);
    let overlays = request
        .overlay_series_kinds
        .iter()
        .map(|kind| kind.as_str())
        .collect::<Vec<_>>()
        .join(", ")
        .if_empty("-");
    let rows = vec![
        KvRow::new("Subject", subject.clone())
            .with_tooltip(format!("Active chart subject\n{subject}"))
            .copyable(),
        KvRow::new("Kind", request.series_kind.as_str()),
        KvRow::new("Range", request.options.range.as_str()),
        KvRow::new("Compare", request.comparison_subjects.len().to_string()),
        KvRow::new("Overlays", overlays).with_tooltip("Overlay series on this chart"),
        KvRow::new("History", state.recent_plots.len().to_string()),
    ];
    kv_grid(ui, "charts_plot_request_grid", &rows);

    if let Some(series) = find_series(&snapshot.time_series, &request.subject, request.series_kind)
    {
        ui.separator();
        ui.label(egui::RichText::new("Source").strong());
        let source_rows = vec![
            KvRow::new("Points", series.points.len().to_string()),
            KvRow::new("Source", series.source.clone())
                .with_short_value(format_source(&series.source))
                .with_tooltip("Series-level source; point-level provenance is in the table")
                .copyable(),
            KvRow::new("Status", series.status.clone()),
            KvRow::new("Unit", series.unit.clone()),
        ];
        kv_grid(ui, "charts_series_source_grid", &source_rows);
    }
}

#[derive(Clone, Debug)]
struct ChartDataRow {
    date: String,
    series: String,
    value: f64,
    source: String,
    status: String,
}

fn series_table(
    ui: &mut egui::Ui,
    id: &str,
    series: &[&TimeSeries],
    range: PlotRange,
    max_height: f32,
    table_state: &mut TableState,
) {
    ui.label(egui::RichText::new("Series data").strong());
    let rows = sorted_chart_rows(series, range, table_state.sort.as_ref());
    TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .resizable(true)
        .auto_shrink(false)
        .max_scroll_height(max_height.max(150.0))
        .column(Column::initial(110.0).at_least(88.0))
        .column(Column::initial(180.0).at_least(130.0).clip(true))
        .column(Column::initial(110.0).at_least(86.0))
        .column(Column::initial(110.0).at_least(86.0))
        .column(Column::remainder().at_least(120.0))
        .header(18.0, |mut header| {
            header.col(|ui| crate::pages::sortable_header_cell(ui, table_state, COL_DATE, "Date"));
            header.col(|ui| {
                crate::pages::sortable_header_cell(ui, table_state, COL_SERIES, "Series")
            });
            header
                .col(|ui| crate::pages::sortable_header_cell(ui, table_state, COL_VALUE, "Value"));
            header.col(|ui| {
                crate::pages::sortable_header_cell(ui, table_state, COL_SOURCE, "Source")
            });
            header.col(|ui| {
                crate::pages::sortable_header_cell(ui, table_state, COL_STATUS, "Status")
            });
        })
        .body(|mut body| {
            for row_data in rows {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        ui.label(&row_data.date);
                    });
                    row.col(|ui| {
                        ui.label(&row_data.series);
                    });
                    row.col(|ui| {
                        ui.monospace(format_number(row_data.value, 4));
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&row_data.source));
                    });
                    row.col(|ui| {
                        ui.label(&row_data.status);
                    });
                });
            }
        });
}

fn sorted_chart_rows(
    series: &[&TimeSeries],
    range: PlotRange,
    sort: Option<&SortSpec>,
) -> Vec<ChartDataRow> {
    let mut rows = series
        .iter()
        .flat_map(|series| {
            visible_points(series, range)
                .iter()
                .map(|point| ChartDataRow {
                    date: point.date.clone(),
                    series: series.label.clone(),
                    value: point.value,
                    source: point.source.clone(),
                    status: point.status.clone(),
                })
        })
        .collect::<Vec<_>>();

    if let Some(sort) = sort {
        rows.sort_by(|left, right| {
            sort.direction
                .apply(compare_chart_rows(left, right, &sort.column))
                .then_with(|| left.series.cmp(&right.series))
        });
    } else {
        rows.sort_by(|left, right| {
            right
                .date
                .cmp(&left.date)
                .then_with(|| left.series.cmp(&right.series))
        });
    }
    rows
}

fn compare_chart_rows(left: &ChartDataRow, right: &ChartDataRow, column: &str) -> Ordering {
    match column {
        COL_DATE => left.date.cmp(&right.date),
        COL_SERIES => left.series.cmp(&right.series),
        COL_VALUE => left.value.total_cmp(&right.value),
        COL_SOURCE => left.source.cmp(&right.source),
        COL_STATUS => left.status.cmp(&right.status),
        _ => Ordering::Equal,
    }
}

fn plot_series_for_request<'a>(
    request: &PlotRequest,
    all_series: &'a [TimeSeries],
) -> Vec<&'a TimeSeries> {
    let mut series = Vec::new();
    if let Some(primary) = find_series(all_series, &request.subject, request.series_kind) {
        series.push(primary);
    }

    for overlay_kind in &request.overlay_series_kinds {
        if let Some(overlay) = find_series(all_series, &request.subject, *overlay_kind) {
            series.push(overlay);
        }
    }

    for subject in &request.comparison_subjects {
        if let Some(comparison) = find_series(all_series, subject, request.series_kind) {
            series.push(comparison);
        }
    }

    series
}

fn available_sources_for_request(request: &PlotRequest, all_series: &[TimeSeries]) -> Vec<String> {
    let mut sources = plot_series_for_request(request, all_series)
        .iter()
        .flat_map(|series| {
            std::iter::once(series.source.clone())
                .chain(series.points.iter().map(|point| point.source.clone()))
        })
        .collect::<Vec<_>>();
    sources.sort();
    sources.dedup();
    sources
}

fn visible_points(series: &TimeSeries, range: PlotRange) -> &[TimeSeriesPoint] {
    let Some(max_points) = range.max_points() else {
        return &series.points;
    };
    let start = series.points.len().saturating_sub(max_points);
    &series.points[start..]
}

fn has_mixed_units(series: &[&TimeSeries]) -> bool {
    let Some(first) = series.first() else {
        return false;
    };
    series.iter().any(|series| series.unit != first.unit)
}

fn data_kind_for_series(kind: TimeSeriesKind) -> DataKind {
    match kind {
        TimeSeriesKind::Price | TimeSeriesKind::MarketValue => DataKind::Price,
        TimeSeriesKind::Nav => DataKind::Nav,
        TimeSeriesKind::Distribution => DataKind::Distributions,
        TimeSeriesKind::FxRate => DataKind::Fx,
        TimeSeriesKind::PortfolioValue
        | TimeSeriesKind::PortfolioPnL
        | TimeSeriesKind::ProjectedIncome
        | TimeSeriesKind::CurvePoint
        | TimeSeriesKind::Yield
        | TimeSeriesKind::Custom => DataKind::Derived,
    }
}

fn subject_choices(snapshot: &DashboardSnapshot) -> Vec<SubjectChoice> {
    let mut choices = vec![SubjectChoice {
        key: subject_key(&AnalysisSubject::WorkspacePortfolio(
            snapshot.workspace.id.clone(),
        )),
        label: format!("Portfolio | {}", snapshot.workspace.name),
        short_label: "Portfolio".to_owned(),
        subject: AnalysisSubject::WorkspacePortfolio(snapshot.workspace.id.clone()),
    }];

    if let Some(selected) =
        crate::charts::plot_request_from_selected(&snapshot.selected, TimeSeriesKind::Price, "")
    {
        let label = subject_label(snapshot, &selected.subject);
        choices.push(SubjectChoice {
            key: format!("selected:{}", subject_key(&selected.subject)),
            label: format!("selected | {label}"),
            short_label: label,
            subject: selected.subject,
        });
    }

    for fund in &snapshot.funds {
        for listing in &fund.listings {
            let subject = AnalysisSubject::FundListing {
                fund_id: fund.id.clone(),
                listing_id: listing.id.clone(),
            };
            choices.push(SubjectChoice {
                key: subject_key(&subject),
                label: format!("{} | {} | {}", listing.ticker, listing.currency, fund.name),
                short_label: listing.ticker.clone(),
                subject,
            });
        }
    }

    choices
}

fn subject_key(subject: &AnalysisSubject) -> String {
    match subject {
        AnalysisSubject::WorkspacePortfolio(workspace_id) => format!("portfolio:{workspace_id}"),
        AnalysisSubject::Fund(fund_id) => format!("fund:{fund_id}"),
        AnalysisSubject::FundListing {
            fund_id,
            listing_id,
        } => format!("listing:{fund_id}:{listing_id}"),
        AnalysisSubject::Holding { ticker, source } => format!("holding:{ticker}:{source}"),
        AnalysisSubject::Cash(currency) => format!("cash:{currency}"),
        AnalysisSubject::SyntheticModel(model_id) => format!("model:{model_id}"),
    }
}

pub fn subject_label(snapshot: &DashboardSnapshot, subject: &AnalysisSubject) -> String {
    match subject {
        AnalysisSubject::WorkspacePortfolio(workspace_id) => snapshot
            .workspaces
            .iter()
            .find(|workspace| workspace.id == *workspace_id)
            .map(|workspace| workspace.name.clone())
            .unwrap_or_else(|| workspace_id.clone()),
        AnalysisSubject::Fund(fund_id) => snapshot
            .find_fund_by_id(fund_id)
            .map(|fund| fund.name.clone())
            .unwrap_or_else(|| fund_id.clone()),
        AnalysisSubject::FundListing {
            fund_id,
            listing_id,
        } => snapshot
            .find_fund_by_id(fund_id)
            .and_then(|fund| {
                fund.listings
                    .iter()
                    .find(|listing| listing.id == *listing_id)
                    .map(|listing| listing.ticker.clone())
            })
            .unwrap_or_else(|| listing_id.clone()),
        AnalysisSubject::Holding { ticker, source } => format!("{ticker} via {source}"),
        AnalysisSubject::Cash(currency) => format!("Cash {currency}"),
        AnalysisSubject::SyntheticModel(model_id) => model_id.clone(),
    }
}

trait EmptyLabel {
    fn if_empty(self, fallback: &str) -> String;
}

impl EmptyLabel for String {
    fn if_empty(self, fallback: &str) -> String {
        if self.is_empty() {
            fallback.to_owned()
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table_state::SortDirection;

    #[test]
    fn chart_rows_sort_by_value_desc() {
        let subject = AnalysisSubject::WorkspacePortfolio("workspace-main".to_owned());
        let series = TimeSeries::new(
            "s",
            subject,
            "Series",
            TimeSeriesKind::PortfolioValue,
            "GBP",
            vec![
                TimeSeriesPoint::new("2026-06-19", 1.0, "FRESH", "seed"),
                TimeSeriesPoint::new("2026-06-20", 3.0, "FRESH", "seed"),
            ],
        );
        let series_refs = vec![&series];
        let rows = sorted_chart_rows(
            &series_refs,
            PlotRange::All,
            Some(&SortSpec::new(COL_VALUE, SortDirection::Desc)),
        );

        assert_eq!(rows[0].value, 3.0);
    }
}
