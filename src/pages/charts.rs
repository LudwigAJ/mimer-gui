use crate::app_model::DashboardSnapshot;
use crate::charts::{
    ChartPanelState, ChartSeriesPreset, PlotRange, PlotRequest, build_plot_request,
};
use crate::domain::AnalysisSubject;
use crate::pages::{format_number, format_source, header_cell, page_heading};
use crate::timeseries::{TimeSeries, TimeSeriesKind, TimeSeriesPoint, find_series};
use eframe::egui;
use egui_extras::{Column, TableBuilder};
use egui_plot::{Line, Plot, PlotPoints};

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

    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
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
                return;
            };

            plot_workspace(ui, state, &request, snapshot);
        });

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
    state: &ChartPanelState,
    request: &PlotRequest,
    snapshot: &DashboardSnapshot,
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_min_width(620.0);
            plot_area(ui, request, &snapshot.time_series);
        });
        ui.separator();
        ui.vertical(|ui| plot_metadata(ui, state, request, snapshot));
    });

    if request.options.show_table {
        ui.add_space(6.0);
        let series = plot_series_for_request(request, &snapshot.time_series);
        if series.is_empty() {
            ui.monospace("No chart data. Try: plot portfolio");
        } else {
            series_table(ui, "charts_series_table", &series, request.options.range);
        }
    }
}

fn plot_area(ui: &mut egui::Ui, request: &PlotRequest, all_series: &[TimeSeries]) {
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

    Plot::new("charts_active_plot")
        .height(300.0)
        .allow_scroll(false)
        .show(ui, |plot_ui| {
            for series in &series {
                plot_ui.line(line_from_series(series, request.options.range));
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
    egui::Grid::new("charts_plot_request_grid")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            ui.label("Subject");
            ui.monospace(subject_label(snapshot, &request.subject));
            ui.end_row();
            ui.label("Kind");
            ui.label(request.series_kind.as_str());
            ui.end_row();
            ui.label("Range");
            ui.label(request.options.range.as_str());
            ui.end_row();
            ui.label("Compare");
            ui.label(request.comparison_subjects.len().to_string());
            ui.end_row();
            ui.label("Overlays");
            ui.label(
                request
                    .overlay_series_kinds
                    .iter()
                    .map(|kind| kind.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
                    .if_empty("-"),
            );
            ui.end_row();
            ui.label("History");
            ui.label(state.recent_plots.len().to_string());
            ui.end_row();
        });

    if let Some(series) = find_series(&snapshot.time_series, &request.subject, request.series_kind)
    {
        ui.separator();
        ui.label(egui::RichText::new("Source").strong());
        ui.monospace(format!("Points: {}", series.points.len()));
        ui.monospace(format_source(&series.source));
        ui.monospace(format!("Status: {}", series.status));
        ui.monospace(format!("Unit: {}", series.unit));
    }
}

fn series_table(ui: &mut egui::Ui, id: &str, series: &[&TimeSeries], range: PlotRange) {
    ui.label(egui::RichText::new("Series data").strong());
    TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .resizable(true)
        .max_scroll_height(260.0)
        .column(Column::initial(110.0).at_least(88.0))
        .column(Column::initial(180.0).at_least(130.0).clip(true))
        .column(Column::initial(110.0).at_least(86.0))
        .column(Column::initial(110.0).at_least(86.0))
        .column(Column::remainder().at_least(120.0))
        .header(18.0, |mut header| {
            for label in ["Date", "Series", "Value", "Source", "Status"] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for series in series {
                for point in visible_points(series, range).iter().rev() {
                    body.row(20.0, |mut row| {
                        row.col(|ui| {
                            ui.label(&point.date);
                        });
                        row.col(|ui| {
                            ui.label(&series.label);
                        });
                        row.col(|ui| {
                            ui.monospace(format_number(point.value, 4));
                        });
                        row.col(|ui| {
                            ui.monospace(format_source(&point.source));
                        });
                        row.col(|ui| {
                            ui.label(&point.status);
                        });
                    });
                }
            }
        });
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
