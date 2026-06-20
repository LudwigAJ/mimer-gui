use crate::api::types::ApiConfig;
use crate::app_model::DashboardSnapshot;
use crate::domain::{
    Alert, Distribution, DocumentSnapshot, ExposureBreakdown, Fund, HoldingExposure,
    InstrumentResolutionRequest, InstrumentResolutionResult, JobRun, PortfolioSummary, Position,
    ScheduledJob, Workspace,
};
use crate::timeseries::TimeSeries;

pub trait DataProvider {
    fn load_workspaces(&self) -> Vec<Workspace>;
    fn load_portfolio_summary(&self, workspace_id: &str) -> PortfolioSummary;
    fn load_positions(&self, workspace_id: &str) -> Vec<Position>;
    fn load_funds(&self) -> Vec<Fund>;
    fn load_distributions(&self) -> Vec<Distribution>;
    fn load_holdings(&self) -> Vec<HoldingExposure>;
    fn load_exposure(&self, workspace_id: &str) -> ExposureBreakdown;
    fn load_alerts(&self, workspace_id: &str) -> Vec<Alert>;
    fn load_documents(&self) -> Vec<DocumentSnapshot>;
    fn load_jobs(&self) -> (Vec<ScheduledJob>, Vec<JobRun>);
    fn load_time_series(&self, workspace_id: &str) -> Vec<TimeSeries>;
    fn resolve_instrument(
        &self,
        request: &InstrumentResolutionRequest,
    ) -> InstrumentResolutionResult;
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub enum DataRequest {
    LoadDashboard { workspace_id: String },
    RefreshAll { workspace_id: String },
    ResolveInstrument(InstrumentResolutionRequest),
    RunJob { job_name: String },
    LoadFundDetail { fund_id: String },
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub enum DataResponse {
    DashboardLoaded(DashboardSnapshot),
    InstrumentResolved(InstrumentResolutionResult),
    JobRunUpdated(JobRun),
    Error { request: String, message: String },
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct ApiDataProvider {
    config: ApiConfig,
}

#[allow(dead_code)]
impl ApiDataProvider {
    pub fn new(config: ApiConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &ApiConfig {
        &self.config
    }
}
