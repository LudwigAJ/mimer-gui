use crate::app_model::SelectedInstrument;
use crate::domain::AnalysisSubject;
use crate::source::SourceSelection;
use crate::table_state::{TableId, TableState};
use crate::timeseries::TimeSeriesKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlotRange {
    OneMonth,
    ThreeMonths,
    SixMonths,
    OneYear,
    All,
}

impl PlotRange {
    pub const ALL: [Self; 5] = [
        Self::OneMonth,
        Self::ThreeMonths,
        Self::SixMonths,
        Self::OneYear,
        Self::All,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OneMonth => "1M",
            Self::ThreeMonths => "3M",
            Self::SixMonths => "6M",
            Self::OneYear => "1Y",
            Self::All => "All",
        }
    }

    pub fn max_points(self) -> Option<usize> {
        match self {
            Self::OneMonth => Some(2),
            Self::ThreeMonths => Some(4),
            Self::SixMonths => Some(7),
            Self::OneYear => Some(13),
            Self::All => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartSeriesPreset {
    Price,
    Nav,
    NavVsPrice,
    MarketValue,
    PortfolioValue,
    Dividends,
    ProjectedIncome,
}

impl ChartSeriesPreset {
    pub const ALL: [Self; 7] = [
        Self::Price,
        Self::Nav,
        Self::NavVsPrice,
        Self::MarketValue,
        Self::PortfolioValue,
        Self::Dividends,
        Self::ProjectedIncome,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Price => "Price",
            Self::Nav => "NAV",
            Self::NavVsPrice => "NAV vs Price",
            Self::MarketValue => "Market value",
            Self::PortfolioValue => "Portfolio value",
            Self::Dividends => "Dividends",
            Self::ProjectedIncome => "Projected income",
        }
    }

    pub fn primary_kind(self) -> TimeSeriesKind {
        match self {
            Self::Price => TimeSeriesKind::Price,
            Self::Nav | Self::NavVsPrice => TimeSeriesKind::Nav,
            Self::MarketValue => TimeSeriesKind::MarketValue,
            Self::PortfolioValue => TimeSeriesKind::PortfolioValue,
            Self::Dividends => TimeSeriesKind::Distribution,
            Self::ProjectedIncome => TimeSeriesKind::ProjectedIncome,
        }
    }

    pub fn overlay_kinds(self) -> Vec<TimeSeriesKind> {
        match self {
            Self::NavVsPrice => vec![TimeSeriesKind::Price],
            Self::Price
            | Self::Nav
            | Self::MarketValue
            | Self::PortfolioValue
            | Self::Dividends
            | Self::ProjectedIncome => Vec::new(),
        }
    }

    pub fn from_request(request: &PlotRequest) -> Self {
        match (request.series_kind, request.overlay_series_kinds.as_slice()) {
            (TimeSeriesKind::Nav, [TimeSeriesKind::Price, ..]) => Self::NavVsPrice,
            (TimeSeriesKind::Price, _) => Self::Price,
            (TimeSeriesKind::Nav, _) => Self::Nav,
            (TimeSeriesKind::MarketValue, _) => Self::MarketValue,
            (TimeSeriesKind::PortfolioValue, _) => Self::PortfolioValue,
            (TimeSeriesKind::Distribution, _) => Self::Dividends,
            (TimeSeriesKind::ProjectedIncome, _) => Self::ProjectedIncome,
            _ => Self::Price,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlotOptions {
    pub range: PlotRange,
    pub show_table: bool,
}

impl Default for PlotOptions {
    fn default() -> Self {
        Self {
            range: PlotRange::OneYear,
            show_table: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlotRequest {
    pub subject: AnalysisSubject,
    pub series_kind: TimeSeriesKind,
    pub label: String,
    pub comparison_subjects: Vec<AnalysisSubject>,
    pub overlay_series_kinds: Vec<TimeSeriesKind>,
    pub options: PlotOptions,
}

impl PlotRequest {
    pub fn new(
        subject: AnalysisSubject,
        series_kind: TimeSeriesKind,
        label: impl Into<String>,
    ) -> Self {
        Self {
            subject,
            series_kind,
            label: label.into(),
            comparison_subjects: Vec::new(),
            overlay_series_kinds: Vec::new(),
            options: PlotOptions::default(),
        }
    }

    pub fn with_overlay(mut self, kind: TimeSeriesKind) -> Self {
        if !self.overlay_series_kinds.contains(&kind) {
            self.overlay_series_kinds.push(kind);
        }
        self
    }

    pub fn with_comparison(mut self, subject: AnalysisSubject) -> Self {
        if !self.comparison_subjects.contains(&subject) {
            self.comparison_subjects.push(subject);
        }
        self
    }
}

#[derive(Clone, Debug)]
pub struct ChartPanelState {
    pub active_plot: Option<PlotRequest>,
    pub selected_range: PlotRange,
    pub show_table: bool,
    pub recent_plots: Vec<PlotRequest>,
    pub overlay_subject_key: String,
    pub source_selection: SourceSelection,
    pub data_table: TableState,
}

impl Default for ChartPanelState {
    fn default() -> Self {
        Self {
            active_plot: None,
            selected_range: PlotRange::OneYear,
            show_table: true,
            recent_plots: Vec::new(),
            overlay_subject_key: String::new(),
            source_selection: SourceSelection::Canonical,
            data_table: TableState::new(TableId::ChartSeriesData),
        }
    }
}

impl ChartPanelState {
    pub fn set_plot(&mut self, mut request: PlotRequest) {
        request.options.range = self.selected_range;
        request.options.show_table = self.show_table;
        self.remember_plot(&request);
        self.active_plot = Some(request);
    }

    pub fn sync_options(&mut self) {
        if let Some(request) = &mut self.active_plot {
            request.options.range = self.selected_range;
            request.options.show_table = self.show_table;
        }
    }

    pub fn select_recent(&mut self, index: usize) -> bool {
        let Some(request) = self.recent_plots.get(index).cloned() else {
            return false;
        };
        self.set_plot(request);
        true
    }

    pub fn add_comparison_subject(&mut self, subject: AnalysisSubject) -> bool {
        let Some(request) = &mut self.active_plot else {
            return false;
        };
        if request.subject == subject || request.comparison_subjects.contains(&subject) {
            return false;
        }
        request.comparison_subjects.push(subject);
        let request = request.clone();
        self.remember_plot(&request);
        true
    }

    pub fn clear_overlays(&mut self) -> bool {
        let Some(request) = &mut self.active_plot else {
            return false;
        };
        if request.overlay_series_kinds.is_empty() && request.comparison_subjects.is_empty() {
            return false;
        }
        request.overlay_series_kinds.clear();
        request.comparison_subjects.clear();
        let request = request.clone();
        self.remember_plot(&request);
        true
    }

    fn remember_plot(&mut self, request: &PlotRequest) {
        self.recent_plots
            .retain(|recent| !same_plot_identity(recent, request));
        self.recent_plots.insert(0, request.clone());
        self.recent_plots.truncate(8);
    }
}

pub fn build_plot_request(
    subject: AnalysisSubject,
    label_prefix: impl Into<String>,
    preset: ChartSeriesPreset,
) -> PlotRequest {
    let label = format!("{} {}", label_prefix.into(), preset.label());
    let mut request = PlotRequest::new(subject, preset.primary_kind(), label);
    for overlay in preset.overlay_kinds() {
        request = request.with_overlay(overlay);
    }
    request
}

fn same_plot_identity(left: &PlotRequest, right: &PlotRequest) -> bool {
    left.subject == right.subject
        && left.series_kind == right.series_kind
        && left.comparison_subjects == right.comparison_subjects
        && left.overlay_series_kinds == right.overlay_series_kinds
        && left.label == right.label
}

pub fn plot_request_from_selected(
    selected: &SelectedInstrument,
    series_kind: TimeSeriesKind,
    label: impl Into<String>,
) -> Option<PlotRequest> {
    let fund_id = selected.fund_id.as_ref()?.clone();
    let subject = match selected.listing_id.as_ref() {
        Some(listing_id) => AnalysisSubject::FundListing {
            fund_id,
            listing_id: listing_id.clone(),
        },
        None => AnalysisSubject::Fund(fund_id),
    };
    Some(PlotRequest::new(subject, series_kind, label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_plot_request_from_selected_listing() {
        let selected = SelectedInstrument {
            fund_id: Some("fund-vusa".to_owned()),
            listing_id: Some("listing-vusa".to_owned()),
        };

        let request = plot_request_from_selected(&selected, TimeSeriesKind::Price, "VUSA")
            .expect("selected listing should create a plot request");

        assert_eq!(request.series_kind, TimeSeriesKind::Price);
        assert_eq!(
            request.subject,
            AnalysisSubject::FundListing {
                fund_id: "fund-vusa".to_owned(),
                listing_id: "listing-vusa".to_owned()
            }
        );
    }

    #[test]
    fn keeps_recent_plot_history_deduplicated() {
        let mut state = ChartPanelState::default();
        let subject = AnalysisSubject::WorkspacePortfolio("workspace-main".to_owned());
        let first = PlotRequest::new(subject.clone(), TimeSeriesKind::PortfolioValue, "Portfolio");
        let second = PlotRequest::new(subject, TimeSeriesKind::ProjectedIncome, "Income");

        state.set_plot(first.clone());
        state.set_plot(second.clone());
        state.set_plot(first);

        assert_eq!(state.recent_plots.len(), 2);
        assert_eq!(state.recent_plots[0].label, "Portfolio");
        assert_eq!(state.recent_plots[1].label, "Income");
    }

    #[test]
    fn builds_nav_vs_price_request_from_preset() {
        let subject = AnalysisSubject::FundListing {
            fund_id: "fund-vusa".to_owned(),
            listing_id: "listing-vusa".to_owned(),
        };

        let request = build_plot_request(subject, "VUSA", ChartSeriesPreset::NavVsPrice);

        assert_eq!(request.series_kind, TimeSeriesKind::Nav);
        assert_eq!(request.overlay_series_kinds, vec![TimeSeriesKind::Price]);
        assert_eq!(
            ChartSeriesPreset::from_request(&request),
            ChartSeriesPreset::NavVsPrice
        );
    }

    #[test]
    fn adds_and_clears_comparison_overlays() {
        let mut state = ChartPanelState::default();
        state.set_plot(PlotRequest::new(
            AnalysisSubject::FundListing {
                fund_id: "fund-vusa".to_owned(),
                listing_id: "listing-vusa".to_owned(),
            },
            TimeSeriesKind::Price,
            "VUSA Price",
        ));

        assert!(state.add_comparison_subject(AnalysisSubject::FundListing {
            fund_id: "fund-isf".to_owned(),
            listing_id: "listing-isf".to_owned(),
        }));
        assert!(state.clear_overlays());
        assert!(
            state
                .active_plot
                .as_ref()
                .is_some_and(|plot| plot.comparison_subjects.is_empty())
        );
    }
}
