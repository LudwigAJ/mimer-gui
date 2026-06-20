use crate::api::types::DataMode;
use crate::domain::{
    Alert, Distribution, DocumentSnapshot, ExposureBreakdown, Fund, FundListing, HoldingExposure,
    InvestableNode, JobRun, PortfolioSummary, Position, ScheduledJob, Workspace,
};
use crate::format::{fmt_source, fmt_status};
use crate::timeseries::TimeSeries;

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub enum LoadState<T> {
    Idle,
    Loading,
    Loaded(T),
    Error(String),
}

impl<T> LoadState<T> {
    pub fn as_loaded(&self) -> Option<&T> {
        match self {
            Self::Loaded(value) => Some(value),
            Self::Idle | Self::Loading | Self::Error(_) => None,
        }
    }

    pub fn as_loaded_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Loaded(value) => Some(value),
            Self::Idle | Self::Loading | Self::Error(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum RefreshStatus {
    Fresh,
    Stale,
    Refreshing,
    Error,
}

impl RefreshStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "FRESH",
            Self::Stale => "STALE",
            Self::Refreshing => "RUNNING",
            Self::Error => "FAILED",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectedInstrument {
    pub fund_id: Option<String>,
    pub listing_id: Option<String>,
}

impl SelectedInstrument {
    pub fn clear(&mut self) {
        self.fund_id = None;
        self.listing_id = None;
    }

    pub fn select_fund(&mut self, fund_id: impl Into<String>) {
        self.fund_id = Some(fund_id.into());
        self.listing_id = None;
    }

    pub fn select_listing(&mut self, fund_id: impl Into<String>, listing_id: impl Into<String>) {
        self.fund_id = Some(fund_id.into());
        self.listing_id = Some(listing_id.into());
    }

    pub fn is_empty(&self) -> bool {
        self.fund_id.is_none()
    }
}

#[derive(Clone, Debug)]
pub struct DashboardSnapshot {
    pub workspace: Workspace,
    pub workspaces: Vec<Workspace>,
    pub portfolio_summary: PortfolioSummary,
    pub positions: Vec<Position>,
    pub funds: Vec<Fund>,
    pub distributions: Vec<Distribution>,
    pub holdings: Vec<HoldingExposure>,
    pub exposures: ExposureBreakdown,
    pub alerts: Vec<Alert>,
    pub documents: Vec<DocumentSnapshot>,
    pub scheduled_jobs: Vec<ScheduledJob>,
    pub job_runs: Vec<JobRun>,
    pub portfolio_tree: InvestableNode,
    pub time_series: Vec<TimeSeries>,
    pub selected: SelectedInstrument,
    pub last_refresh_at: String,
    pub data_mode: DataMode,
    pub data_status: RefreshStatus,
}

impl DashboardSnapshot {
    pub fn selected_fund(&self) -> Option<&Fund> {
        let fund_id = self.selected.fund_id.as_deref()?;
        self.find_fund_by_id(fund_id)
    }

    pub fn selected_listing(&self) -> Option<&FundListing> {
        let listing_id = self.selected.listing_id.as_deref()?;
        self.funds
            .iter()
            .flat_map(|fund| fund.listings.iter())
            .find(|listing| listing.id == listing_id)
    }

    pub fn selected_context_label(&self) -> String {
        let Some(fund) = self.selected_fund() else {
            return "Selected: -".to_owned();
        };

        if let Some(listing) = self.selected_listing() {
            let position = self
                .positions
                .iter()
                .find(|position| position.fund_id == fund.id && position.listing_id == listing.id);
            let status = position
                .map(|position| fmt_status(position.freshness.as_str()))
                .unwrap_or_else(|| fmt_status(&fund.status));
            let source = position
                .map(|position| fmt_source(&position.source))
                .unwrap_or_else(|| fmt_source(&listing.source));
            format!(
                "Selected: {} | {} | {} | {} | {} | {} | {}",
                listing.ticker,
                fund.name,
                fund.isin,
                listing.exchange,
                listing.currency,
                status,
                source
            )
        } else {
            format!(
                "Selected: - | {} | {} | - | {} | {} | {}",
                fund.name,
                fund.isin,
                fund.base_currency,
                fmt_status(&fund.status),
                fmt_source(&fund.source)
            )
        }
    }

    #[allow(dead_code)]
    pub fn find_fund_by_ticker(&self, ticker: &str) -> Option<(&Fund, &FundListing)> {
        self.funds.iter().find_map(|fund| {
            fund.listings
                .iter()
                .find(|listing| listing.ticker.eq_ignore_ascii_case(ticker))
                .map(|listing| (fund, listing))
        })
    }

    pub fn find_fund_by_id(&self, fund_id: &str) -> Option<&Fund> {
        self.funds.iter().find(|fund| fund.id == fund_id)
    }
}
