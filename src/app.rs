use crate::api::client::DataProvider;
use crate::api::types::{ApiConnectionStatus, AuthMode, DataMode};
use crate::app_info;
use crate::app_model::{DashboardSnapshot, LoadState, RefreshStatus, SelectedInstrument};
use crate::charts::{ChartPanelState, PlotRequest};
use crate::command::{
    COMMAND_SUGGESTIONS, CommandAction, CommandHistory, CommandOutcome, match_command,
};
use crate::compute::portfolio::{apply_position_overrides, build_investable_tree};
use crate::debounce::DebouncedValue;
use crate::domain::{AnalysisSubject, Workspace};
use crate::mock_data::MockDataProvider;
use crate::navigation::{NavigationEntry, NavigationStack};
use crate::pages::add_instrument::AddInstrumentState;
use crate::pages::alerts::AlertsState;
use crate::pages::compare::CompareState;
use crate::pages::curves::CurvesState;
use crate::pages::dividends::DividendsState;
use crate::pages::documents::DocumentsState;
use crate::pages::etfs::EtfsState;
use crate::pages::fund_detail::FundDetailState;
use crate::pages::hierarchy::HierarchyState;
use crate::pages::holdings::HoldingsState;
use crate::pages::jobs::JobsState;
use crate::pages::portfolio::PortfolioState;
use crate::pages::search::SearchState;
use crate::pages::settings::SettingsState;
use crate::pages::spreads::SpreadsState;
use crate::pages::{
    Page, add_instrument, alerts, analytics, charts as charts_page, compare, curves, diffs,
    dividends, documents, etfs, exposure, fund_detail, hierarchy as hierarchy_page, holdings, jobs,
    portfolio, search, settings, spreads,
};
use crate::source::{
    DataKind, SourcePolicy, SourceSelection, mock_available_sources_for, resolve_source_selection,
};
use crate::storage::{StorageManager, StorageSummary, StoredAppSettings, StoredUiState};
use crate::timeseries::TimeSeriesKind;
use crate::ui::metrics;
use crate::ui_state::LayoutState;
use eframe::egui;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const PREFERENCES_KEY: &str = "mimer.preferences.v1";
const PREFERENCE_WRITE_DEBOUNCE: Duration = Duration::from_millis(900);
const COMMAND_INPUT_ID: &str = "mimer_command_input";
const COMMAND_GO_WIDTH: f32 = 42.0;
const COMMAND_SEARCH_WIDTH: f32 = 64.0;

#[derive(Clone, Debug)]
enum AppAction {
    Open(NavigationEntry),
    OpenDocumentIndex(usize),
    Plot(PlotRequest),
    Navigate(Page),
    ClearRowOverrides(String),
    MakeActive {
        subject: AnalysisSubject,
        label: String,
    },
    Copy {
        label: String,
        text: String,
    },
    Feedback(String),
    Back,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CopyPayload {
    label: String,
    text: String,
}

impl CopyPayload {
    fn new(label: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            text: text.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SubjectContext {
    subject: AnalysisSubject,
    label: String,
    tooltip: String,
}

pub struct MimerApp {
    egui_ctx: egui::Context,
    provider: MockDataProvider,
    snapshot: LoadState<DashboardSnapshot>,
    refresh_receiver: Option<mpsc::Receiver<DashboardSnapshot>>,
    selected_workspace_id: String,
    page: Page,
    navigation: NavigationStack,
    refresh_count: u32,
    command_input: String,
    command_feedback: String,
    command_history: CommandHistory,
    focus_command_next_frame: bool,
    show_command_help: bool,
    show_status_legend: bool,
    add_instrument: AddInstrumentState,
    alerts: AlertsState,
    portfolio: PortfolioState,
    hierarchy: HierarchyState,
    charts: ChartPanelState,
    etfs: EtfsState,
    dividends: DividendsState,
    documents: DocumentsState,
    fund_detail: FundDetailState,
    holdings: HoldingsState,
    jobs: JobsState,
    curves: CurvesState,
    compare: CompareState,
    spreads: SpreadsState,
    search: SearchState,
    settings: SettingsState,
    layout: LayoutState,
    storage: Option<StorageManager>,
    storage_status: String,
    preference_write: DebouncedValue<AppPreferences>,
    mock_job_message: Option<String>,
    show_about: bool,
}

impl MimerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let provider = MockDataProvider::default();
        let workspaces = provider.load_workspaces();
        let (storage, mut storage_status) = match StorageManager::initialize() {
            Ok(storage) => {
                let summary = storage.summary();
                (Some(storage), format!("READY {}", summary.version_dir))
            }
            Err(err) => (None, format!("UNAVAILABLE: {err}")),
        };
        let disk_preferences =
            storage
                .as_ref()
                .and_then(|storage| match AppPreferences::load_from_storage(storage) {
                    Ok(preferences) => preferences,
                    Err(err) => {
                        storage_status = format!("READY, preference load skipped: {err}");
                        None
                    }
                });
        let preferences = disk_preferences.or_else(|| AppPreferences::load(cc.storage));
        let default_workspace_id = workspaces
            .first()
            .map(|workspace| workspace.id.clone())
            .unwrap_or_else(|| "workspace-main".to_owned());
        let selected_workspace_id = preferences
            .as_ref()
            .and_then(|preferences| preferences.selected_workspace_id.clone())
            .filter(|workspace_id| {
                workspaces
                    .iter()
                    .any(|workspace| workspace.id == *workspace_id)
            })
            .unwrap_or(default_workspace_id);
        let snapshot = load_snapshot(
            &provider,
            &selected_workspace_id,
            SelectedInstrument::default(),
            "2026-06-20 12:00 mock".to_owned(),
        );
        let navigation = NavigationStack::new(home_navigation_entry(&snapshot.workspace));
        let mut settings = SettingsState::default();
        let mut layout = LayoutState::default();
        let mut initial_page = Page::Portfolio;
        if let Some(preferences) = preferences.as_ref() {
            preferences.apply(&mut settings, &mut layout);
            if let Some(page) = preferences.active_page {
                initial_page = page;
            }
        }
        configure_context(
            &cc.egui_ctx,
            settings.theme,
            settings.density,
            settings.zoom_factor,
        );
        let initial_preferences =
            AppPreferences::from_state(&selected_workspace_id, &layout, &settings, initial_page);

        Self {
            egui_ctx: cc.egui_ctx.clone(),
            provider,
            snapshot: LoadState::Loaded(snapshot),
            refresh_receiver: None,
            selected_workspace_id,
            page: initial_page,
            navigation,
            refresh_count: 0,
            command_input: String::new(),
            command_feedback: COMMAND_SUGGESTIONS.to_owned(),
            command_history: CommandHistory::default(),
            focus_command_next_frame: false,
            show_command_help: false,
            show_status_legend: false,
            add_instrument: AddInstrumentState::default(),
            alerts: AlertsState::default(),
            portfolio: PortfolioState::default(),
            hierarchy: HierarchyState::default(),
            charts: ChartPanelState::default(),
            etfs: EtfsState::default(),
            dividends: DividendsState::default(),
            documents: DocumentsState::default(),
            fund_detail: FundDetailState::default(),
            holdings: HoldingsState::default(),
            jobs: JobsState::default(),
            curves: CurvesState::default(),
            compare: CompareState::default(),
            spreads: SpreadsState::default(),
            search: SearchState::default(),
            settings,
            layout,
            storage,
            storage_status,
            preference_write: DebouncedValue::new(initial_preferences, PREFERENCE_WRITE_DEBOUNCE),
            mock_job_message: None,
            show_about: false,
        }
    }

    fn refresh_data(&mut self) {
        if self.refresh_receiver.is_some() {
            self.command_feedback = "CMD: refresh already running".to_owned();
            return;
        }

        self.refresh_count = self.refresh_count.saturating_add(1);
        let selected = self
            .snapshot
            .as_loaded()
            .map(|snapshot| snapshot.selected.clone())
            .unwrap_or_default();
        let refresh_time = format!("2026-06-20 12:{:02} mock", self.refresh_count % 60);
        let provider = self.provider.clone();
        let workspace_id = self.selected_workspace_id.clone();
        let (sender, receiver) = mpsc::channel();
        let ctx = self.egui_ctx.clone();

        if let Some(snapshot) = self.snapshot.as_loaded_mut() {
            snapshot.data_status = RefreshStatus::Refreshing;
        } else {
            self.snapshot = LoadState::Loading;
        }

        thread::spawn(move || {
            let snapshot = load_snapshot(&provider, &workspace_id, selected, refresh_time);
            if sender.send(snapshot).is_ok() {
                ctx.request_repaint();
            }
        });

        self.refresh_receiver = Some(receiver);
        self.command_feedback = CommandOutcome::Refreshed.feedback();
    }

    fn poll_refresh_worker(&mut self) {
        let Some(result) = self.refresh_receiver.as_ref().map(mpsc::Receiver::try_recv) else {
            return;
        };

        match result {
            Ok(mut snapshot) => {
                self.refresh_receiver = None;
                if snapshot.workspace.id != self.selected_workspace_id {
                    self.command_feedback =
                        "CMD: discarded stale refresh; queued current workspace".to_owned();
                    self.refresh_data();
                    return;
                }
                let workspace_changed = self
                    .snapshot
                    .as_loaded()
                    .is_none_or(|current| current.workspace.id != snapshot.workspace.id);
                let override_result = self.apply_portfolio_overrides(&mut snapshot);
                if workspace_changed {
                    self.navigation =
                        NavigationStack::new(home_navigation_entry(&snapshot.workspace));
                    self.page = Page::Portfolio;
                }
                self.snapshot = LoadState::Loaded(snapshot);
                self.command_feedback = override_result.unwrap_or_else(|| {
                    if self.portfolio.overrides.is_empty() {
                        "CMD: refreshed mock data".to_owned()
                    } else {
                        format!(
                            "CMD: refreshed mock data | MANUAL {}",
                            self.portfolio.overrides.len()
                        )
                    }
                });
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.refresh_receiver = None;
                self.snapshot = LoadState::Error("mock refresh worker disconnected".to_owned());
                self.command_feedback = "CMD: refresh failed".to_owned();
            }
        }
    }

    fn current_preferences(&self) -> AppPreferences {
        AppPreferences::from_state(
            &self.selected_workspace_id,
            &self.layout,
            &self.settings,
            self.page,
        )
    }

    fn schedule_preference_write(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let preferences = self.current_preferences();
        if &preferences != self.preference_write.editable_value() {
            self.preference_write.set_pending(preferences, now);
        }
        if let Some(delay) = self.preference_write.remaining_delay(now) {
            ctx.request_repaint_after(delay);
        }
        if self.preference_write.commit_if_due(now) {
            let preferences = self.preference_write.committed().clone();
            self.persist_preferences_to_disk(&preferences);
        }
    }

    fn persist_preferences_to_disk(&mut self, preferences: &AppPreferences) {
        let Some(storage) = self.storage.as_ref() else {
            return;
        };
        let (settings, ui_state) = preferences.to_storage_documents();
        match storage
            .save_settings(&settings)
            .and_then(|()| storage.save_ui_state(&ui_state))
        {
            Ok(()) => {
                self.storage_status = format!("READY {}", storage.paths().version_dir().display());
            }
            Err(err) => {
                self.storage_status = format!("WRITE FAILED: {err}");
            }
        }
    }

    fn storage_summary(&self) -> Option<StorageSummary> {
        self.storage.as_ref().map(StorageManager::summary)
    }

    fn apply_portfolio_overrides(&self, snapshot: &mut DashboardSnapshot) -> Option<String> {
        if self.portfolio.overrides.is_empty() {
            return None;
        }

        match apply_position_overrides(
            &mut snapshot.positions,
            &snapshot.portfolio_summary.base_currency,
            &self.portfolio.overrides,
        ) {
            Ok(summary) => {
                snapshot.portfolio_summary = summary;
                snapshot.portfolio_tree = build_investable_tree(
                    &snapshot.workspace,
                    &snapshot.portfolio_summary,
                    &snapshot.positions,
                    &snapshot.funds,
                    &snapshot.holdings,
                );
                None
            }
            Err(err) => Some(format!(
                "CMD: refresh loaded, override replay failed: {err}"
            )),
        }
    }

    fn cancel_active_edit(&mut self) -> bool {
        match self.page {
            Page::Portfolio if self.portfolio.table.edit.is_editing() => {
                self.portfolio.table.edit.cancel();
                self.portfolio.edit_error = None;
                true
            }
            Page::Settings if self.settings.has_pending_changes() => {
                self.settings.revert_pending();
                true
            }
            _ => false,
        }
    }

    fn zoom_in(&mut self) {
        self.settings.zoom_in();
        self.egui_ctx.set_zoom_factor(self.settings.zoom_factor);
        self.command_feedback = format!("VIEW: zoom {}%", self.settings.zoom_percent());
    }

    fn zoom_out(&mut self) {
        self.settings.zoom_out();
        self.egui_ctx.set_zoom_factor(self.settings.zoom_factor);
        self.command_feedback = format!("VIEW: zoom {}%", self.settings.zoom_percent());
    }

    fn reset_zoom(&mut self) {
        self.settings.reset_zoom();
        self.egui_ctx.set_zoom_factor(self.settings.zoom_factor);
        self.command_feedback = "VIEW: zoom reset to 100%".to_owned();
    }

    fn copy_to_clipboard(&mut self, payload: CopyPayload) -> CommandOutcome {
        self.egui_ctx.copy_text(payload.text);
        CommandOutcome::Copied(payload.label)
    }

    fn copy_selected_payload(&self) -> Option<CopyPayload> {
        let snapshot = self.snapshot.as_loaded()?;

        match self.page {
            Page::Portfolio => {
                if let Some(cell) = self.portfolio.table.selected_cell.as_ref() {
                    return Some(CopyPayload::new(
                        cell.display_value.clone(),
                        cell.raw_value.clone(),
                    ));
                }
                if let Some(position) = self
                    .portfolio
                    .table
                    .selected_index()
                    .and_then(|index| snapshot.positions.get(index))
                {
                    return Some(CopyPayload::new(
                        format!("row {}", position.ticker),
                        portfolio_row_copy_text(
                            position,
                            &snapshot.portfolio_summary.base_currency,
                        ),
                    ));
                }
            }
            Page::Etfs => {
                if let Some(fund) = self
                    .etfs
                    .table
                    .selected_index()
                    .and_then(|index| snapshot.funds.get(index))
                {
                    return Some(CopyPayload::new(
                        fund.listings
                            .first()
                            .map(|listing| listing.ticker.clone())
                            .unwrap_or_else(|| fund.isin.clone()),
                        fund_row_copy_text(fund),
                    ));
                }
            }
            Page::Documents | Page::DocumentViewer => {
                if let Some(document) = self
                    .documents
                    .table
                    .selected_index()
                    .and_then(|index| snapshot.documents.get(index))
                {
                    return Some(CopyPayload::new(
                        format!("document {}", document.ticker),
                        document_row_copy_text(document),
                    ));
                }
            }
            Page::Jobs => {
                if let Some(run) = self
                    .jobs
                    .runs_table
                    .selected_index()
                    .and_then(|index| snapshot.job_runs.get(index))
                {
                    return Some(CopyPayload::new(
                        format!("job run {}", run.id),
                        job_run_copy_text(run),
                    ));
                }
                if let Some(job) = self
                    .jobs
                    .scheduled_table
                    .selected_index()
                    .and_then(|index| snapshot.scheduled_jobs.get(index))
                {
                    return Some(CopyPayload::new(
                        format!("job {}", job.name),
                        scheduled_job_copy_text(job),
                    ));
                }
            }
            Page::Charts => {
                if let Some(request) = self.charts.active_plot.as_ref() {
                    return Some(CopyPayload::new(
                        request.label.clone(),
                        request.label.clone(),
                    ));
                }
            }
            Page::Search => {
                if let Some(result) = self.search.selected_result(snapshot) {
                    return Some(CopyPayload::new(
                        result.label.clone(),
                        search::copy_text_for_result(&result),
                    ));
                }
            }
            Page::Hierarchy
            | Page::FundDetail
            | Page::AddInstrument
            | Page::Dividends
            | Page::Holdings
            | Page::Exposure
            | Page::Alerts
            | Page::Analytics
            | Page::Curves
            | Page::Compare
            | Page::Spreads
            | Page::Diffs
            | Page::Settings => {}
        }

        selected_subject_payload(snapshot)
    }

    fn copy_active_payload(&self) -> Option<CopyPayload> {
        let active = self.active_subject_context()?;
        Some(CopyPayload::new(active.label.clone(), active.label))
    }

    fn active_subject_context(&self) -> Option<SubjectContext> {
        let snapshot = self.snapshot.as_loaded()?;
        match self.page {
            Page::Portfolio => Some(SubjectContext {
                subject: AnalysisSubject::WorkspacePortfolio(snapshot.workspace.id.clone()),
                label: snapshot.workspace.name.clone(),
                tooltip: format!(
                    "Active: workspace portfolio\nBase: {}\nValue: {}",
                    snapshot.portfolio_summary.base_currency,
                    crate::format::fmt_money(
                        &snapshot.portfolio_summary.base_currency,
                        snapshot.portfolio_summary.total_value,
                    )
                ),
            }),
            Page::Charts => self.charts.active_plot.as_ref().map(|request| {
                let label = charts_page::subject_label(snapshot, &request.subject);
                SubjectContext {
                    subject: request.subject.clone(),
                    label,
                    tooltip: format!(
                        "Active chart subject\nSeries: {}\nPlot: {}\nRange: {}",
                        request.series_kind.as_str(),
                        request.label,
                        request.options.range.as_str(),
                    ),
                }
            }),
            Page::Documents | Page::DocumentViewer => {
                if let Some(document) = self
                    .documents
                    .table
                    .selected_index()
                    .and_then(|index| snapshot.documents.get(index))
                {
                    return Some(SubjectContext {
                        subject: AnalysisSubject::Fund(document.fund_id.clone()),
                        label: format!("{} {}", document.ticker, document.document_type),
                        tooltip: format!(
                            "Active document\nDate: {}\nStatus: {}\nSource: {}",
                            document.latest_date,
                            document.status,
                            crate::format::fmt_source(&document.source),
                        ),
                    });
                }
                active_from_selected(snapshot)
            }
            Page::FundDetail
            | Page::Etfs
            | Page::Hierarchy
            | Page::Dividends
            | Page::Holdings
            | Page::Exposure
            | Page::Alerts
            | Page::Analytics
            | Page::Curves
            | Page::Compare
            | Page::Spreads
            | Page::Jobs
            | Page::Diffs
            | Page::Search
            | Page::Settings
            | Page::AddInstrument => active_from_selected(snapshot),
        }
        .or_else(|| {
            Some(SubjectContext {
                subject: AnalysisSubject::WorkspacePortfolio(snapshot.workspace.id.clone()),
                label: snapshot.workspace.name.clone(),
                tooltip: "Active: workspace portfolio".to_owned(),
            })
        })
    }

    fn active_plot_request(&self) -> Option<PlotRequest> {
        let active = self.active_subject_context()?;
        let series_kind = match &active.subject {
            AnalysisSubject::WorkspacePortfolio(_) => TimeSeriesKind::PortfolioValue,
            AnalysisSubject::Fund(_)
            | AnalysisSubject::FundListing { .. }
            | AnalysisSubject::Holding { .. }
            | AnalysisSubject::Cash(_)
            | AnalysisSubject::SyntheticModel(_) => TimeSeriesKind::Price,
        };
        Some(PlotRequest::new(
            active.subject,
            series_kind,
            format!("{} {}", active.label, series_kind.as_str()),
        ))
    }

    fn active_source_summary(&self) -> Option<String> {
        let active = self.active_subject_context()?;
        let kind = self.active_data_kind();
        let (available, canonical) = mock_available_sources_for(&active.subject, kind);
        let resolved =
            resolve_source_selection(&available, &SourceSelection::Canonical, Some(canonical));
        Some(format!(
            "{} | {} | {}",
            kind.as_str(),
            resolved.effective_label(),
            resolved.status_label()
        ))
    }

    fn active_data_kind(&self) -> DataKind {
        match self.page {
            Page::Documents | Page::DocumentViewer => DataKind::Documents,
            Page::Holdings => DataKind::Holdings,
            Page::Dividends => DataKind::Distributions,
            Page::Charts => self
                .charts
                .active_plot
                .as_ref()
                .map(|request| data_kind_for_series(request.series_kind))
                .unwrap_or(DataKind::Price),
            Page::Analytics | Page::Compare | Page::Spreads => DataKind::Derived,
            Page::Curves => DataKind::Fx,
            Page::FundDetail
            | Page::Portfolio
            | Page::Etfs
            | Page::Hierarchy
            | Page::Exposure
            | Page::Alerts
            | Page::Jobs
            | Page::Diffs
            | Page::Search
            | Page::Settings
            | Page::AddInstrument => DataKind::Facts,
        }
    }

    fn handle_table_keyboard(&mut self, ctx: &egui::Context) {
        let mut pending_page = None;
        let mut feedback = None;

        let Some(snapshot) = self.snapshot.as_loaded_mut() else {
            return;
        };

        match self.page {
            Page::Portfolio => {
                if portfolio::handle_keyboard(
                    ctx,
                    &snapshot.positions,
                    &mut snapshot.selected,
                    &mut self.portfolio,
                ) {
                    pending_page = Some(Page::FundDetail);
                    feedback = Some(CommandOutcome::Navigated(Page::FundDetail).feedback());
                }
            }
            Page::Etfs => {
                if etfs::handle_keyboard(
                    ctx,
                    &snapshot.funds,
                    &mut snapshot.selected,
                    &mut self.etfs,
                ) {
                    pending_page = Some(Page::FundDetail);
                    feedback = Some(CommandOutcome::Navigated(Page::FundDetail).feedback());
                }
            }
            Page::Jobs => {
                if jobs::handle_keyboard(
                    ctx,
                    &snapshot.scheduled_jobs,
                    &snapshot.job_runs,
                    &mut self.mock_job_message,
                    &mut self.jobs,
                ) {
                    feedback = self.mock_job_message.clone();
                }
            }
            Page::Documents => {
                if documents::handle_keyboard(
                    ctx,
                    &snapshot.documents,
                    &snapshot.funds,
                    &mut snapshot.selected,
                    &mut self.documents,
                ) {
                    pending_page = Some(Page::DocumentViewer);
                    feedback = Some(CommandOutcome::Navigated(Page::DocumentViewer).feedback());
                }
            }
            Page::Alerts => {
                if alerts::handle_keyboard(
                    ctx,
                    &snapshot.alerts,
                    &snapshot.funds,
                    &mut snapshot.selected,
                    &mut self.alerts,
                ) {
                    feedback = Some("CMD: selected alert instrument".to_owned());
                }
            }
            Page::FundDetail
            | Page::Hierarchy
            | Page::Charts
            | Page::AddInstrument
            | Page::Dividends
            | Page::Holdings
            | Page::Exposure
            | Page::Analytics
            | Page::Curves
            | Page::Compare
            | Page::Spreads
            | Page::DocumentViewer
            | Page::Diffs
            | Page::Search
            | Page::Settings => {}
        }

        if let Some(page) = pending_page {
            if page == Page::FundDetail
                && let Some(entry) = selected_navigation_entry(snapshot, page)
            {
                self.navigation.open(entry);
            }
            self.page = page;
        }
        if let Some(feedback) = feedback {
            self.command_feedback = feedback;
        }
    }

    fn handle_shortcuts(&mut self, ui: &egui::Ui) {
        if consume_shortcut(ui.ctx(), egui::Key::K) {
            self.focus_command_next_frame = true;
            self.command_feedback = "CMD: focus command".to_owned();
        }
        if consume_shortcut(ui.ctx(), egui::Key::F) {
            self.page = Page::Search;
            self.search.focus_query_next_frame = true;
            self.command_feedback = "CMD: opened Search".to_owned();
        }
        if consume_shortcut(ui.ctx(), egui::Key::Plus)
            || consume_shortcut(ui.ctx(), egui::Key::Equals)
        {
            self.zoom_in();
        }
        if consume_shortcut(ui.ctx(), egui::Key::Minus) {
            self.zoom_out();
        }
        if consume_shortcut(ui.ctx(), egui::Key::Num0) {
            self.reset_zoom();
        }
        if !ui.ctx().text_edit_focused() && consume_shortcut(ui.ctx(), egui::Key::C) {
            let outcome = self
                .copy_selected_payload()
                .or_else(|| self.copy_active_payload())
                .map(|payload| self.copy_to_clipboard(payload))
                .unwrap_or_else(|| CommandOutcome::Error("nothing selected to copy".to_owned()));
            self.command_feedback = outcome.feedback();
        }
        if ui
            .ctx()
            .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F5))
            || consume_shortcut(ui.ctx(), egui::Key::R)
        {
            self.refresh_data();
        }
        if consume_shortcut(ui.ctx(), egui::Key::Num1) {
            self.page = Page::Portfolio;
            self.command_feedback = CommandOutcome::Navigated(Page::Portfolio).feedback();
        }
        if consume_shortcut(ui.ctx(), egui::Key::Num2) {
            self.page = Page::Etfs;
            self.command_feedback = CommandOutcome::Navigated(Page::Etfs).feedback();
        }
        if consume_shortcut(ui.ctx(), egui::Key::Num3) {
            self.page = Page::FundDetail;
            self.command_feedback = CommandOutcome::Navigated(Page::FundDetail).feedback();
        }
        if consume_shortcut(ui.ctx(), egui::Key::Num4) {
            self.page = Page::Jobs;
            self.command_feedback = CommandOutcome::Navigated(Page::Jobs).feedback();
        }
        if consume_shortcut(ui.ctx(), egui::Key::Num5) {
            self.page = Page::Alerts;
            self.command_feedback = CommandOutcome::Navigated(Page::Alerts).feedback();
        }
        if consume_shortcut(ui.ctx(), egui::Key::Num6) {
            self.page = Page::Documents;
            self.command_feedback = CommandOutcome::Navigated(Page::Documents).feedback();
        }
        if consume_shortcut(ui.ctx(), egui::Key::I) {
            self.layout.show_inspector = !self.layout.show_inspector;
            self.command_feedback =
                CommandOutcome::Toggled("inspector", self.layout.show_inspector).feedback();
        }
        if consume_shortcut(ui.ctx(), egui::Key::B) {
            self.layout.show_left_navigation = !self.layout.show_left_navigation;
            self.command_feedback =
                CommandOutcome::Toggled("left navigation", self.layout.show_left_navigation)
                    .feedback();
        }
        if ui
            .ctx()
            .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if self.cancel_active_edit() {
                self.command_feedback = "CMD: cancelled edit".to_owned();
            } else {
                self.show_command_help = false;
                self.show_status_legend = false;
                if self.command_input.is_empty() {
                    self.command_feedback = "CMD: cleared message".to_owned();
                } else {
                    self.command_input.clear();
                    self.command_feedback = "CMD: cleared command".to_owned();
                }
            }
        }

        self.handle_table_keyboard(ui.ctx());
    }

    fn top_menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Workspace", |ui| {
                self.menu_nav(ui, "Switch Workspace", Page::Settings);
                self.menu_nav(ui, "Workspace Settings", Page::Settings);
                self.menu_mock(ui, "Import Portfolio CSV", "MOCK import portfolio CSV");
                self.menu_mock(
                    ui,
                    "Export Workspace Snapshot",
                    "MOCK export workspace snapshot",
                );
                if ui.button("Refresh Workspace").clicked() {
                    self.refresh_data();
                    ui.close();
                }
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    ui.close();
                }
            });

            ui.menu_button("Instruments", |ui| {
                self.menu_nav(ui, "Search", Page::Search);
                self.menu_nav(ui, "Add / Resolve Instrument", Page::AddInstrument);
                self.menu_nav(ui, "Open Selected Instrument", Page::FundDetail);
                self.menu_nav(ui, "Compare Instruments", Page::Compare);
                self.menu_nav(ui, "Open Spreads", Page::Spreads);
                self.menu_nav(ui, "View Holdings", Page::Holdings);
                self.menu_nav(ui, "View Distributions", Page::Dividends);
                self.menu_nav(ui, "View Documents", Page::Documents);
                self.menu_mock(ui, "Pin Instrument", "MOCK pinned selected instrument");
                if ui.button("Clear Selection").clicked() {
                    if let Some(snapshot) = self.snapshot.as_loaded_mut() {
                        snapshot.selected.clear();
                    }
                    self.command_feedback = "DONE clear selection".to_owned();
                    ui.close();
                }
            });

            ui.menu_button("Portfolio", |ui| {
                self.menu_nav(ui, "Portfolio Summary", Page::Portfolio);
                self.menu_nav(ui, "Positions", Page::Portfolio);
                self.menu_nav(ui, "Portfolio Hierarchy", Page::Hierarchy);
                self.menu_nav(ui, "Income Projection", Page::Dividends);
                self.menu_nav(ui, "Exposure Breakdown", Page::Exposure);
                if ui.button("Plot Portfolio Value").clicked() {
                    if let Some(snapshot) = self.snapshot.as_loaded() {
                        self.open_plot(PlotRequest::new(
                            AnalysisSubject::WorkspacePortfolio(snapshot.workspace.id.clone()),
                            TimeSeriesKind::PortfolioValue,
                            format!("{} value", snapshot.workspace.name),
                        ));
                    }
                    ui.close();
                }
                self.menu_mock(
                    ui,
                    "Recompute Mock Analytics",
                    "DONE recompute mock analytics",
                );
                self.menu_mock(ui, "Export Positions Table", "MOCK export positions table");
            });

            ui.menu_button("Analytics", |ui| {
                self.menu_nav(ui, "Open Analytics", Page::Analytics);
                self.menu_nav(ui, "Open Charts", Page::Charts);
                self.menu_mock(ui, "Run Mock Regression", "QUEUED mock regression");
                self.menu_nav(ui, "Open NAV Calculator", Page::Analytics);
                self.menu_nav(ui, "Open Pricing Sandbox", Page::Analytics);
                self.menu_mock(
                    ui,
                    "Explain Selected Number",
                    "MOCK explain selected number",
                );
                self.menu_nav(ui, "Show Stale Data Diagnostics", Page::Analytics);
            });

            ui.menu_button("Curves", |ui| {
                self.menu_nav(ui, "Open Curves", Page::Curves);
                self.menu_nav(ui, "New Curve View", Page::Curves);
                self.menu_nav(ui, "Compare Curve Snapshots", Page::Curves);
                self.menu_mock(
                    ui,
                    "Toggle Zero / Discount / Par / Spread",
                    "MOCK curve type toggle",
                );
                self.menu_mock(ui, "Export Curve Table", "MOCK export curve table");
            });

            ui.menu_button("Data", |ui| {
                if ui.button("Refresh All").clicked() {
                    self.refresh_data();
                    ui.close();
                }
                self.menu_mock(ui, "Refresh Prices", "QUEUED price refresh");
                self.menu_mock(ui, "Refresh FX", "QUEUED FX refresh");
                self.menu_mock(ui, "Refresh Holdings", "QUEUED holdings refresh");
                self.menu_mock(ui, "Refresh Documents", "QUEUED document refresh");
                self.menu_mock(
                    ui,
                    "View Data Sources",
                    "MOCK data sources are visible in tables",
                );
                self.menu_mock(ui, "View Provenance", "MOCK provenance tags enabled");
                self.menu_nav(ui, "Show Manual Overrides", Page::Analytics);
                self.menu_nav(ui, "Show Diagnostics", Page::Analytics);
                self.menu_mock(
                    ui,
                    "Show Source Conflicts",
                    "MOCK source conflicts in diagnostics",
                );
                self.menu_nav(ui, "Show Changes", Page::Diffs);
            });

            ui.menu_button("Jobs", |ui| {
                self.menu_nav(ui, "Scheduled Jobs", Page::Jobs);
                self.menu_nav(ui, "Recent Job Runs", Page::Jobs);
                self.menu_run_job(ui, "Run Selected Job", "SELECTED_JOB");
                self.menu_run_job(ui, "Run Price Ingestion", "PRICE_INGESTION");
                self.menu_run_job(ui, "Run FX Ingestion", "FX_INGESTION");
                self.menu_nav(ui, "Show Job Logs", Page::Jobs);
            });

            ui.menu_button("View", |ui| {
                if ui
                    .checkbox(
                        &mut self.layout.show_left_navigation,
                        "Toggle Left Navigation",
                    )
                    .clicked()
                {
                    self.command_feedback = "DONE toggle left navigation".to_owned();
                }
                if ui
                    .checkbox(&mut self.layout.show_inspector, "Toggle Inspector")
                    .clicked()
                {
                    self.command_feedback = "DONE toggle inspector".to_owned();
                }
                if ui
                    .checkbox(&mut self.layout.show_context_strip, "Toggle Context Strip")
                    .clicked()
                {
                    self.command_feedback = "DONE toggle context strip".to_owned();
                }
                if ui
                    .checkbox(&mut self.layout.show_status_bar, "Toggle Status Bar")
                    .clicked()
                {
                    self.command_feedback = "DONE toggle status bar".to_owned();
                }
                if ui.button("Compact Density").clicked() {
                    self.settings.density = settings::DensityPreference::Compact;
                    self.command_feedback = "SETTINGS: density changed to Compact".to_owned();
                    ui.close();
                }
                if ui.button("Comfortable Density").clicked() {
                    self.settings.density = settings::DensityPreference::Comfortable;
                    self.command_feedback = "SETTINGS: density changed to Comfortable".to_owned();
                    ui.close();
                }
                if ui.button("Dark Mode").clicked() {
                    self.settings.theme = settings::ThemePreference::Dark;
                    self.command_feedback = "SETTINGS: theme changed to Dark".to_owned();
                    ui.close();
                }
                ui.separator();
                if ui
                    .button("Zoom In")
                    .on_hover_text("Ctrl/Cmd++ or Ctrl/Cmd+=")
                    .clicked()
                {
                    self.zoom_in();
                    ui.close();
                }
                if ui.button("Zoom Out").on_hover_text("Ctrl/Cmd+-").clicked() {
                    self.zoom_out();
                    ui.close();
                }
                if ui
                    .button("Reset Zoom")
                    .on_hover_text("Ctrl/Cmd+0")
                    .clicked()
                {
                    self.reset_zoom();
                    ui.close();
                }
                if ui.button("Reset Layout").clicked() {
                    self.layout = LayoutState::default();
                    self.command_feedback = "DONE reset layout".to_owned();
                    ui.close();
                }
            });

            ui.menu_button("Help", |ui| {
                if ui.button("Keyboard Shortcuts").clicked() {
                    self.show_command_help = true;
                    self.command_feedback = CommandOutcome::Help.feedback();
                    ui.close();
                }
                if ui.button("Command Examples").clicked() {
                    self.show_command_help = true;
                    self.command_feedback = CommandOutcome::Help.feedback();
                    ui.close();
                }
                if ui.button("Chart Commands").clicked() {
                    self.show_command_help = true;
                    self.command_feedback = "CMD: chart commands opened".to_owned();
                    ui.close();
                }
                if ui.button("Navigation Commands").clicked() {
                    self.show_command_help = true;
                    self.command_feedback = "CMD: navigation commands opened".to_owned();
                    ui.close();
                }
                if ui.button("Override Behaviour").clicked() {
                    self.show_command_help = true;
                    self.command_feedback = "CMD: override behaviour opened".to_owned();
                    ui.close();
                }
                if ui.button("Data Status Legend").clicked() {
                    self.show_status_legend = true;
                    self.command_feedback = CommandOutcome::Legend.feedback();
                    ui.close();
                }
                if ui.button("About").clicked() {
                    self.show_about = true;
                    self.command_feedback = "CMD: opened About".to_owned();
                    ui.close();
                }
            });
        });
    }

    fn menu_nav(&mut self, ui: &mut egui::Ui, label: &str, page: Page) {
        if ui.button(label).clicked() {
            self.page = page;
            self.command_feedback = format!("DONE open {}", page.label());
            ui.close();
        }
    }

    fn menu_mock(&mut self, ui: &mut egui::Ui, label: &str, feedback: &str) {
        if ui.button(label).clicked() {
            self.command_feedback = feedback.to_owned();
            ui.close();
        }
    }

    fn menu_run_job(&mut self, ui: &mut egui::Ui, label: &str, job_name: &str) {
        if ui.button(label).clicked() {
            self.page = Page::Jobs;
            let message = format!("QUEUED mock job {job_name}");
            self.mock_job_message = Some(message.clone());
            self.command_feedback = message;
            ui.close();
        }
    }

    fn top_toolbar(&mut self, ui: &mut egui::Ui) {
        let mut run_command = false;
        let mut search_clicked = false;
        let mut nav_action = None;

        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.navigation.can_go_back(), egui::Button::new("<"))
                .on_hover_text("Back")
                .clicked()
            {
                nav_action = Some(CommandAction::Back);
            }
            if ui
                .add_enabled(self.navigation.can_go_forward(), egui::Button::new(">"))
                .on_hover_text("Forward")
                .clicked()
            {
                nav_action = Some(CommandAction::Forward);
            }
            if ui.button("Home").on_hover_text("Workspace home").clicked() {
                nav_action = Some(CommandAction::Home);
            }
            ui.label("Command");
            let command_hint = if command_input_has_focus(ui.ctx()) || self.focus_command_next_frame
            {
                "Enter run | Up/Down history | / VUSA search"
            } else {
                "ticker / page / command / search"
            };
            let trailing_width =
                COMMAND_GO_WIDTH + COMMAND_SEARCH_WIDTH + ui.spacing().item_spacing.x;
            let command_width = (ui.available_width() - trailing_width).max(120.0);
            let command_response = ui.add_sized(
                [command_width, metrics::ROW_HEIGHT_COMPACT],
                egui::TextEdit::singleline(&mut self.command_input)
                    .id(egui::Id::new(COMMAND_INPUT_ID))
                    .hint_text(command_hint),
            );
            if self.focus_command_next_frame {
                command_response.request_focus();
                self.focus_command_next_frame = false;
            }
            if command_response.has_focus()
                && ui
                    .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp))
                && let Some(command) = self.command_history.previous()
            {
                self.command_input = command.to_owned();
            }
            if command_response.has_focus()
                && ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
                })
                && let Some(command) = self.command_history.next()
            {
                self.command_input = command.to_owned();
            }
            if command_response.lost_focus()
                && ui.input(|input| input.key_pressed(egui::Key::Enter))
            {
                run_command = true;
            }
            if ui
                .add_sized(
                    [COMMAND_GO_WIDTH, metrics::ROW_HEIGHT_COMPACT],
                    egui::Button::new("Go"),
                )
                .on_hover_text("Run command")
                .clicked()
            {
                run_command = true;
            }
            if ui
                .add_sized(
                    [COMMAND_SEARCH_WIDTH, metrics::ROW_HEIGHT_COMPACT],
                    egui::Button::new("Search"),
                )
                .on_hover_text("Open Search with the command text as query")
                .clicked()
            {
                search_clicked = true;
            }
        });

        if let Some(action) = nav_action {
            let outcome = self.apply_command_action(action);
            self.command_feedback = outcome.feedback();
        }
        if run_command {
            self.execute_command();
        }
        if search_clicked {
            let query = self.command_input.trim().to_owned();
            let outcome = self.apply_command_action(CommandAction::Search(query));
            self.command_feedback = outcome.feedback();
        }
    }

    fn context_strip(&mut self, ui: &mut egui::Ui) {
        let active_context = self.active_subject_context();
        ui.horizontal(|ui| {
            ui.monospace(self.navigation.breadcrumb_label())
                .on_hover_text("Breadcrumbs for the navigation stack");
            ui.separator();

            match self.snapshot.as_loaded_mut() {
                Some(snapshot) => {
                    if let Some(active) = active_context.as_ref() {
                        ui.monospace(format!("Active: {}", active.label))
                            .on_hover_text(&active.tooltip)
                            .on_hover_cursor(egui::CursorIcon::Help);
                        ui.separator();
                    }
                    ui.monospace(snapshot.selected_context_label())
                        .on_hover_text(snapshot.selected_subject_tooltip())
                        .on_hover_cursor(egui::CursorIcon::Help);
                    ui.separator();
                    ui.monospace(format!("Page: {}", self.page.label()));
                    if !snapshot.selected.is_empty() && ui.button("Clear").clicked() {
                        snapshot.selected.clear();
                    }
                }
                None => {
                    ui.monospace("Breadcrumbs: - | Selected: - | Page: -");
                }
            }
        });
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        let running_jobs = self
            .snapshot
            .as_loaded()
            .map(|snapshot| {
                snapshot
                    .job_runs
                    .iter()
                    .filter(|run| run.status == crate::domain::JobStatus::Running)
                    .count()
            })
            .unwrap_or_default();
        let last_refresh = self
            .snapshot
            .as_loaded()
            .map(|snapshot| compact_last_refresh_label(snapshot.last_refresh_at.as_str()))
            .unwrap_or("-");
        let (workspace, mode, data_status, base_currency) = self
            .snapshot
            .as_loaded()
            .map(|snapshot| {
                (
                    snapshot.workspace.name.as_str(),
                    snapshot.data_mode.as_str(),
                    snapshot.data_status.as_str(),
                    snapshot.portfolio_summary.base_currency.as_str(),
                )
            })
            .unwrap_or(("-", "MOCK", "-", "-"));
        let command_has_focus = command_input_has_focus(ui.ctx());

        ui.horizontal(|ui| {
            ui.monospace(format!("WS: {workspace}"));
            ui.separator();
            ui.monospace(format!("Mode: {mode}"));
            ui.separator();
            ui.monospace(format!("Data: {data_status}"));
            ui.separator();
            ui.monospace(format!(
                "API: {}",
                ApiConnectionStatus::Disconnected.as_str()
            ));
            ui.separator();
            ui.monospace(format!("Base: {base_currency}"));
            ui.separator();
            ui.monospace(format!("Last refresh: {last_refresh}"));
            ui.separator();
            ui.monospace(format!("{running_jobs} jobs running"));
            ui.separator();
            ui.monospace(self.settings.source_policy.label());
            ui.separator();
            ui.monospace(format!("Zoom: {}%", self.settings.zoom_percent()))
                .on_hover_text("View zoom. Use View menu or Ctrl/Cmd + +, -, 0.");
            ui.separator();
            let storage_summary = self.storage_summary();
            let storage_label = storage_summary
                .as_ref()
                .map(|summary| format!("Storage: schema {}", summary.schema_version))
                .unwrap_or_else(|| "Storage: unavailable".to_owned());
            let storage_tooltip = storage_summary
                .as_ref()
                .map(|summary| {
                    format!(
                        "{}\nVersion: {}\nConfig: {}\nCache: {}",
                        self.storage_status,
                        summary.version_dir,
                        summary.config_dir,
                        summary.cache_status
                    )
                })
                .unwrap_or_else(|| self.storage_status.clone());
            ui.monospace(storage_label)
                .on_hover_text(storage_tooltip)
                .on_hover_cursor(egui::CursorIcon::Help);
            if !command_has_focus && !self.command_feedback.is_empty() {
                ui.separator();
                ui.label(egui::RichText::new(&self.command_feedback).weak());
            }
        });
    }

    fn right_inspector(&mut self, ui: &mut egui::Ui) {
        let mut pending_page = None;
        let mut pending_plot = None;
        let mut pending_clear_row_overrides = None;

        ui.vertical(|ui| {
            ui.label(egui::RichText::new("INSPECTOR").weak());
            ui.separator();

            let Some(snapshot) = self.snapshot.as_loaded_mut() else {
                ui.label("No data loaded.");
                return;
            };

            ui.monospace(format!("Page: {}", self.page.label()));
            ui.monospace(format!("Workspace: {}", snapshot.workspace.name));
            ui.separator();

            match self.page {
                Page::Portfolio => {
                    if let Some(position) = self
                        .portfolio
                        .table
                        .selected_index()
                        .and_then(|index| snapshot.positions.get(index))
                    {
                        let row_override_count = self
                            .portfolio
                            .overrides
                            .iter()
                            .filter(|position_override| {
                                position_override.listing_id == position.listing_id
                            })
                            .count();
                        ui.label(egui::RichText::new("Position").strong());
                        ui.monospace(format!("{} | {}", position.ticker, position.isin));
                        ui.monospace(format!("Units: {:.4}", position.units));
                        ui.monospace(format!(
                            "Price: {}",
                            crate::format::fmt_money(&position.listing_currency, position.price)
                        ));
                        ui.monospace(format!(
                            "Value: {}",
                            crate::format::fmt_money(
                                &snapshot.portfolio_summary.base_currency,
                                position.market_value,
                            )
                        ));
                        ui.monospace(format!(
                            "Weight: {}",
                            crate::format::fmt_percent(position.portfolio_weight_pct)
                        ));
                        ui.monospace(format!(
                            "Income: {}",
                            crate::format::fmt_money(
                                &snapshot.portfolio_summary.base_currency,
                                position.projected_income,
                            )
                        ));
                        ui.monospace(format!(
                            "{} | {}",
                            position.freshness.as_str(),
                            crate::format::fmt_source(&position.source)
                        ));
                        ui.monospace(if row_override_count == 0 {
                            "Overrides: -".to_owned()
                        } else {
                            format!("MANUAL {row_override_count}")
                        });
                        let trace = crate::compute::explain::market_value_trace(
                            position,
                            &snapshot.portfolio_summary.base_currency,
                            row_override_count,
                        );
                        ui.monospace("Market Value = Units x Price");
                        ui.monospace(format!(
                            "{} x {} -> {} | {}",
                            trace
                                .dependencies
                                .first()
                                .map(|dependency| dependency.value_used.as_str())
                                .unwrap_or("-"),
                            trace
                                .dependencies
                                .get(1)
                                .map(|dependency| dependency.value_used.as_str())
                                .unwrap_or("-"),
                            crate::format::fmt_money(&trace.unit, trace.value),
                            if row_override_count > 0 {
                                "DERIVED"
                            } else {
                                "SEED"
                            }
                        ));
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Explain Value").clicked() {
                                pending_page = Some(Page::Analytics);
                            }
                            if ui.button("Plot Price").clicked() {
                                pending_plot = Some(PlotRequest::new(
                                    AnalysisSubject::FundListing {
                                        fund_id: position.fund_id.clone(),
                                        listing_id: position.listing_id.clone(),
                                    },
                                    TimeSeriesKind::Price,
                                    format!("{} Price", position.ticker),
                                ));
                            }
                            if ui.button("Plot Value").clicked() {
                                pending_plot = Some(PlotRequest::new(
                                    AnalysisSubject::FundListing {
                                        fund_id: position.fund_id.clone(),
                                        listing_id: position.listing_id.clone(),
                                    },
                                    TimeSeriesKind::MarketValue,
                                    format!("{} Market value", position.ticker),
                                ));
                            }
                            if ui
                                .add_enabled(
                                    row_override_count > 0,
                                    egui::Button::new("Clear Row Overrides"),
                                )
                                .clicked()
                            {
                                pending_clear_row_overrides = Some(position.listing_id.clone());
                            }
                        });
                        ui.separator();
                    }
                }
                Page::Dividends => {
                    if let Some(distribution) = self
                        .dividends
                        .selected_row
                        .and_then(|index| snapshot.distributions.get(index))
                    {
                        ui.label(egui::RichText::new("Distribution").strong());
                        ui.monospace(format!(
                            "{} | {}",
                            distribution.ticker, distribution.ex_date
                        ));
                        ui.monospace(format!(
                            "Amount: {}",
                            crate::format::fmt_money(&distribution.currency, distribution.amount)
                        ));
                        ui.monospace(format!("Payment: {}", distribution.payment_date));
                        ui.monospace(format!(
                            "{} | {}",
                            crate::format::fmt_status(&distribution.status),
                            crate::format::fmt_source(&distribution.source)
                        ));
                        ui.separator();
                    }
                }
                Page::Holdings => {
                    if let Some(holding) = self
                        .holdings
                        .table
                        .selected_index()
                        .and_then(|index| snapshot.holdings.get(index))
                    {
                        ui.label(egui::RichText::new("Holding").strong());
                        ui.monospace(format!("{} | {}", holding.ticker, holding.company));
                        ui.monospace(format!("Country: {}", holding.country));
                        ui.monospace(format!("Sector: {}", holding.sector));
                        ui.monospace(format!(
                            "Weight: {}",
                            crate::format::fmt_percent(holding.weight_pct)
                        ));
                        ui.monospace(format!("Source ETF: {}", holding.source_etf));
                        ui.monospace(format!(
                            "{} | {}",
                            holding.as_of_date,
                            crate::format::fmt_source(&holding.source)
                        ));
                        ui.separator();
                    }
                }
                Page::Documents => {
                    if let Some(document) = self
                        .documents
                        .table
                        .selected_index()
                        .and_then(|index| snapshot.documents.get(index))
                    {
                        ui.label(egui::RichText::new("Document").strong());
                        ui.monospace(format!("{} | {}", document.ticker, document.document_type));
                        ui.monospace(format!("Date: {}", document.latest_date));
                        ui.monospace(format!(
                            "{} | {}",
                            crate::format::fmt_status(&document.status),
                            crate::format::fmt_source(&document.source)
                        ));
                        ui.monospace(format!("Hash: {}", document.content_hash_change));
                        ui.monospace(format!("Checked: {}", document.last_checked));
                        ui.monospace("Mock diff: metadata-only comparison");
                        if ui.button("Show Changes").clicked() {
                            pending_page = Some(Page::Diffs);
                        }
                        ui.separator();
                    }
                }
                Page::Jobs => {
                    if let Some(run) = self
                        .jobs
                        .runs_table
                        .selected_index()
                        .and_then(|index| snapshot.job_runs.get(index))
                    {
                        ui.label(egui::RichText::new("Job run").strong());
                        ui.monospace(format!("{} | {}", run.job_type, run.status.as_str()));
                        ui.monospace(crate::format::fmt_source(&run.source));
                        ui.monospace(format!("Started: {}", run.started));
                        ui.monospace(format!(
                            "Finished: {}",
                            run.finished.as_deref().unwrap_or("-")
                        ));
                        ui.monospace(format!(
                            "Inserted {} | Updated {} | Failed {}",
                            run.inserted, run.updated, run.failed
                        ));
                        ui.label(&run.message);
                        ui.separator();
                    } else if let Some(job) = self
                        .jobs
                        .scheduled_table
                        .selected_index()
                        .and_then(|index| snapshot.scheduled_jobs.get(index))
                    {
                        ui.label(egui::RichText::new("Scheduled job").strong());
                        ui.monospace(format!("{} | {}", job.name, job.job_type));
                        ui.monospace(crate::format::fmt_source(&job.source));
                        ui.monospace(format!("Cron: {}", job.cron_schedule));
                        ui.monospace(format!("Last: {}", job.last_run));
                        ui.monospace(format!("Next: {}", job.next_run));
                        ui.monospace(format!("Active: {}", crate::pages::bool_text(job.active)));
                        ui.separator();
                    }
                }
                Page::Alerts => {
                    if let Some(alert) = self
                        .alerts
                        .table
                        .selected_index()
                        .and_then(|index| snapshot.alerts.get_mut(index))
                    {
                        ui.label(egui::RichText::new("Alert").strong());
                        ui.monospace(format!("{} | {}", alert.severity.as_str(), alert.category));
                        ui.label(&alert.title);
                        ui.label(&alert.message);
                        ui.monospace(format!(
                            "{} | {}",
                            alert.status,
                            crate::format::fmt_source(&alert.source)
                        ));
                        ui.monospace(format!(
                            "Related: {}",
                            alert.fund_ticker.as_deref().unwrap_or("-")
                        ));
                        ui.checkbox(&mut alert.read, "Read");
                        ui.checkbox(&mut alert.dismissed, "Dismissed");
                        ui.separator();
                    }
                }
                Page::Charts => {
                    if let Some(request) = self.charts.active_plot.as_ref() {
                        let chart_subject = request.subject.clone();
                        let chart_subject_label =
                            charts_page::subject_label(snapshot, &chart_subject);
                        let chart_series_kind = request.series_kind;
                        let chart_range = request.options.range;
                        let chart_overlay_count =
                            request.comparison_subjects.len() + request.overlay_series_kinds.len();
                        ui.label(egui::RichText::new("Chart").strong());
                        ui.monospace(format!(
                            "{} | {}",
                            chart_subject_label,
                            chart_series_kind.as_str()
                        ));
                        ui.monospace(format!("Range: {}", chart_range.as_str()));
                        ui.monospace(format!("Overlays: {chart_overlay_count}"));
                        ui.monospace(format!("Recent: {}", self.charts.recent_plots.len()));
                        if let Some(series) = crate::timeseries::find_series(
                            &snapshot.time_series,
                            &chart_subject,
                            chart_series_kind,
                        ) {
                            ui.monospace(format!("Points: {}", series.points.len()));
                            ui.monospace(format!(
                                "{} | {}",
                                series.status,
                                crate::format::fmt_source(&series.source)
                            ));
                        }
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Open Subject").clicked() {
                                pending_page = Some(page_for_subject(&chart_subject));
                            }
                            if ui.button("Clear Overlays").clicked() {
                                self.charts.clear_overlays();
                            }
                        });
                        ui.separator();
                    }
                }
                Page::Etfs
                | Page::FundDetail
                | Page::Hierarchy
                | Page::AddInstrument
                | Page::Exposure
                | Page::Analytics
                | Page::Curves
                | Page::Compare
                | Page::Spreads
                | Page::DocumentViewer
                | Page::Diffs
                | Page::Search
                | Page::Settings => {}
            }

            let Some(fund) = snapshot.selected_fund() else {
                ui.label("Selected instrument: -");
                ui.label("Select a row or use command search.");
                return;
            };

            ui.label(egui::RichText::new("Instrument").strong());
            if let Some(listing) = snapshot.selected_listing() {
                ui.strong(&listing.ticker);
                ui.label(&fund.name);
                ui.monospace(&fund.isin);
                ui.separator();
                ui.monospace(format!("{} {}", listing.exchange, listing.currency));
                ui.monospace(format!(
                    "Price: {}",
                    crate::format::fmt_money(&listing.currency, listing.last_price)
                ));
                ui.monospace(format!(
                    "Status: {}",
                    crate::format::fmt_status(&listing.status)
                ));
                ui.monospace(crate::format::fmt_source(&listing.source));
            } else {
                ui.strong("-");
                ui.label(&fund.name);
                ui.monospace(&fund.isin);
                ui.monospace(format!("Base ccy: {}", fund.base_currency));
            }
            ui.monospace(format!("Provider: {}", fund.provider));
            ui.monospace(format!(
                "Fund status: {}",
                crate::format::fmt_status(&fund.status)
            ));
            ui.monospace(format!("Last refresh: {}", fund.last_refreshed));
            ui.monospace(crate::format::fmt_source(&fund.source));

            if let Some(position) = snapshot
                .positions
                .iter()
                .find(|position| position.fund_id == fund.id)
            {
                ui.separator();
                ui.monospace(format!(
                    "Value: {}",
                    crate::format::fmt_money(
                        &snapshot.portfolio_summary.base_currency,
                        position.market_value,
                    )
                ));
                ui.monospace(format!(
                    "Weight: {}",
                    crate::format::fmt_percent(position.portfolio_weight_pct)
                ));
                ui.monospace(format!("Freshness: {}", position.freshness.as_str()));
            }

            let document_count = snapshot
                .documents
                .iter()
                .filter(|document| document.fund_id == fund.id)
                .count();
            let alert_count = snapshot
                .alerts
                .iter()
                .filter(|alert| {
                    fund.listings.iter().any(|listing| {
                        alert.fund_ticker.as_deref() == Some(listing.ticker.as_str())
                    })
                })
                .count();
            ui.separator();
            ui.monospace(format!("Docs: {document_count}"));
            ui.monospace(format!("Alerts: {alert_count}"));

            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button("Open Detail").clicked() {
                    pending_page = Some(Page::FundDetail);
                }
                if let Some(listing) = snapshot.selected_listing() {
                    if ui.button("Plot Price").clicked() {
                        pending_plot = Some(PlotRequest::new(
                            AnalysisSubject::FundListing {
                                fund_id: fund.id.clone(),
                                listing_id: listing.id.clone(),
                            },
                            TimeSeriesKind::Price,
                            format!("{} Price", listing.ticker),
                        ));
                    }
                    if ui.button("Plot NAV vs Price").clicked() {
                        pending_plot = Some(
                            PlotRequest::new(
                                AnalysisSubject::FundListing {
                                    fund_id: fund.id.clone(),
                                    listing_id: listing.id.clone(),
                                },
                                TimeSeriesKind::Nav,
                                format!("{} NAV", listing.ticker),
                            )
                            .with_overlay(TimeSeriesKind::Price),
                        );
                    }
                    if ui.button("Plot Distributions").clicked() {
                        pending_plot = Some(PlotRequest::new(
                            AnalysisSubject::FundListing {
                                fund_id: fund.id.clone(),
                                listing_id: listing.id.clone(),
                            },
                            TimeSeriesKind::Distribution,
                            format!("{} Distribution", listing.ticker),
                        ));
                    }
                }
                if ui.button("Compare").clicked() {
                    pending_page = Some(Page::Compare);
                }
                if ui.button("Changes").clicked() {
                    pending_page = Some(Page::Diffs);
                }
                if ui.button("Documents").clicked() {
                    pending_page = Some(Page::Documents);
                }
                if ui.button("Jobs").clicked() {
                    pending_page = Some(Page::Jobs);
                }
                if let Some(listing) = snapshot.selected_listing()
                    && ui
                        .add_enabled(
                            self.portfolio.overrides.iter().any(|position_override| {
                                position_override.listing_id == listing.id
                            }),
                            egui::Button::new("Clear Overrides"),
                        )
                        .clicked()
                {
                    pending_clear_row_overrides = Some(listing.id.clone());
                }
            });
        });

        if let Some(plot) = pending_plot {
            self.open_plot(plot);
        } else if let Some(listing_id) = pending_clear_row_overrides {
            self.clear_row_overrides(&listing_id);
        } else if let Some(page) = pending_page {
            self.page = page;
            self.command_feedback = CommandOutcome::Navigated(page).feedback();
        }
    }

    fn left_navigation(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.label(egui::RichText::new("NAV").weak());
            ui.separator();
            for page in Page::ALL {
                ui.selectable_value(&mut self.page, page, page.label());
            }
        });
    }

    fn command_help_window(&mut self, ctx: &egui::Context) {
        if !self.show_command_help {
            return;
        }

        egui::Window::new("Command Help")
            .open(&mut self.show_command_help)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(COMMAND_SUGGESTIONS);
                ui.separator();
                ui.label(egui::RichText::new("Command examples").strong());
                egui::Grid::new("command_help_grid")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        for (command, meaning) in [
                            ("Ctrl/Cmd+K", "focus command/search"),
                            ("Ctrl/Cmd+F", "open Search workspace"),
                            ("Up / Down", "recall command history"),
                            ("/ VUSA", "open Search with query"),
                            ("search VUSA", "open Search with query"),
                            ("VUSA", "select ticker and open detail"),
                            ("select JEPG", "select instrument by ticker"),
                            ("goto jobs", "open a page"),
                            ("plot portfolio", "chart portfolio value"),
                            ("plot active", "chart the active page subject"),
                            ("plot selected", "chart the selected subject"),
                            ("plot VUSA", "chart selected listing price"),
                            ("plot nav vs price VUSA", "chart NAV with price overlay"),
                            ("plot VUSA vs ISF", "open Charts with comparison overlay"),
                            ("spread VUSA JEPG", "open 1-to-1 spread workflow"),
                            ("VUSA - JEPG", "same as spread VUSA JEPG"),
                            ("plot spread VUSA JEPG", "plot mock spread context"),
                            ("overlay ISF", "add a comparison to the active chart"),
                            ("clear overlays", "remove chart overlays"),
                            ("compare VUSA ISF", "open Compare page"),
                            ("diff VUSA holdings", "open Changes for mock diff topic"),
                            ("copy active", "copy active subject label"),
                            ("copy selected", "copy selected row/cell/subject payload"),
                            ("Ctrl/Cmd+C", "copy selected row/cell or active subject"),
                            ("open active", "open the active page subject"),
                            ("open selected", "open selected subject/document when available"),
                            ("open document", "open selected document inside Mimer"),
                            ("source / sources", "show active source availability/fallback"),
                            ("zoom in / zoom out / zoom reset", "adjust app zoom"),
                            ("Ctrl/Cmd++ / - / 0", "zoom shortcuts"),
                            ("show overrides", "open Analytics override list"),
                            ("clear override(s)", "clear selected row or all overrides"),
                            ("diagnostics", "open Analytics diagnostics"),
                            ("back / forward / home", "navigate stack"),
                            ("refresh", "reload mock snapshot"),
                            ("legend", "open data status legend"),
                            (
                                "right-click rows",
                                "context menus on Portfolio, ETFs, Documents, Jobs, Alerts",
                            ),
                            ("editable cells", "hover shows edit cursor and override tooltip"),
                            ("date fields", "YYYY-MM-DD input; native DatePickerButton unavailable in current egui_extras"),
                            ("double-click document", "open in-app document viewer"),
                            (
                                "toggle inspector/nav/context/status",
                                "show or hide shell panels",
                            ),
                            ("run daily_price_ingestion", "queue local mock job feedback"),
                        ] {
                            ui.monospace(command);
                            ui.label(meaning);
                            ui.end_row();
                        }
                    });
                ui.separator();
                ui.label("Active subject drives page-level actions; selected row/cell drives copy/open/plot selected actions.");
                ui.label("Overrides are local GUI state. Refresh replays them into effective data; clear commands explicitly remove them.");
                ui.label("Source fallback is normal mock behavior: unavailable selected sources fall back visibly to canonical/default.");
            });
    }

    fn status_legend_window(&mut self, ctx: &egui::Context) {
        if !self.show_status_legend {
            return;
        }

        egui::Window::new("Data Status Legend")
            .open(&mut self.show_status_legend)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::Grid::new("status_legend_grid")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        for (tag, meaning) in status_legend_entries() {
                            ui.monospace(tag);
                            ui.label(meaning);
                            ui.end_row();
                        }
                    });
            });
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }

        let storage_summary = self.storage_summary();
        let storage_status = self.storage_status.clone();
        egui::Window::new("About Mimer")
            .open(&mut self.show_about)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.strong(app_info::APP_NAME);
                ui.monospace(app_info::version_label());
                ui.separator();
                egui::Grid::new("about_mimer_grid")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label("Status");
                        ui.monospace("alpha / mock");
                        ui.end_row();
                        ui.label("Backend");
                        ui.monospace("mock/local only");
                        ui.end_row();
                        ui.label("API");
                        ui.monospace(ApiConnectionStatus::DisconnectedMock.as_str());
                        ui.end_row();
                        ui.label("Build");
                        ui.monospace(app_info::window_title());
                        ui.end_row();
                        ui.label("Storage");
                        ui.monospace(&storage_status);
                        ui.end_row();
                        if let Some(summary) = storage_summary.as_ref() {
                            ui.label("Storage schema");
                            ui.monospace(summary.schema_version.to_string());
                            ui.end_row();
                            ui.label("Version folder");
                            ui.monospace(&summary.version_dir)
                                .on_hover_text(&summary.version_dir);
                            ui.end_row();
                        }
                    });
                ui.separator();
                ui.label("Not financial advice. Data may be mock, stale, incomplete, or manually overridden.");
            });
    }

    fn central_content(&mut self, ui: &mut egui::Ui) {
        let mut action = None;
        let storage_summary = self.storage_summary();
        match &mut self.snapshot {
            LoadState::Idle => {
                ui.label("Idle");
            }
            LoadState::Loading => {
                ui.label("Loading...");
            }
            LoadState::Error(message) => {
                ui.colored_label(egui::Color32::RED, message);
            }
            LoadState::Loaded(snapshot) => {
                action = Self::render_loaded_page(
                    ui,
                    snapshot,
                    &self.provider,
                    &mut self.page,
                    &mut self.add_instrument,
                    &mut self.alerts,
                    &mut self.portfolio,
                    &mut self.hierarchy,
                    &mut self.charts,
                    &mut self.etfs,
                    &mut self.dividends,
                    &mut self.documents,
                    &mut self.fund_detail,
                    &mut self.holdings,
                    &mut self.jobs,
                    &mut self.curves,
                    &mut self.compare,
                    &mut self.spreads,
                    &mut self.search,
                    &mut self.settings,
                    &mut self.layout,
                    &mut self.selected_workspace_id,
                    &mut self.mock_job_message,
                    storage_summary.as_ref(),
                );
            }
        }

        if let Some(action) = action {
            self.apply_app_action(action);
        }
    }

    fn apply_app_action(&mut self, action: AppAction) {
        match action {
            AppAction::Open(entry) => {
                self.open_navigation_entry(entry);
            }
            AppAction::OpenDocumentIndex(index) => {
                let entry = self.snapshot.as_loaded().and_then(|snapshot| {
                    snapshot
                        .documents
                        .get(index)
                        .map(|document| document_navigation_entry(snapshot, document))
                });
                if let Some(entry) = entry {
                    self.documents.table.select(index);
                    self.open_navigation_entry(entry);
                } else {
                    self.command_feedback = "CMD: document search result unavailable".to_owned();
                }
            }
            AppAction::Plot(request) => {
                self.open_plot(request);
            }
            AppAction::Navigate(page) => {
                self.page = page;
                self.command_feedback = CommandOutcome::Navigated(page).feedback();
            }
            AppAction::ClearRowOverrides(listing_id) => {
                self.clear_row_overrides(&listing_id);
            }
            AppAction::MakeActive { subject, label } => {
                if let Some(snapshot) = self.snapshot.as_loaded_mut() {
                    apply_subject_selection(snapshot, &subject);
                }
                self.command_feedback = format!("ACTIVE: {label}");
            }
            AppAction::Copy { label, text } => {
                let outcome = self.copy_to_clipboard(CopyPayload::new(label, text));
                self.command_feedback = outcome.feedback();
            }
            AppAction::Feedback(message) => {
                self.command_feedback = message;
            }
            AppAction::Back => {
                let outcome = self.go_back();
                self.command_feedback = outcome.feedback();
            }
        }
    }

    fn open_navigation_entry(&mut self, entry: NavigationEntry) {
        if let Some(snapshot) = self.snapshot.as_loaded_mut() {
            apply_subject_selection(snapshot, &entry.subject);
        }
        self.page = entry.page;
        self.command_feedback = format!("CMD: opened {}", entry.label);
        self.navigation.open(entry);
    }

    fn open_plot(&mut self, request: PlotRequest) {
        let label = request.label.clone();
        let breadcrumbs = {
            let mut labels = self.navigation.current().breadcrumbs.clone();
            if labels.last().is_none_or(|last| last != "Charts") {
                labels.push("Charts".to_owned());
            }
            labels
        };
        let entry = NavigationEntry::new(request.subject.clone(), label.clone(), Page::Charts)
            .with_breadcrumbs(breadcrumbs);
        if let Some(snapshot) = self.snapshot.as_loaded_mut() {
            apply_subject_selection(snapshot, &request.subject);
        }
        self.charts.set_plot(request);
        self.page = Page::Charts;
        self.navigation.open(entry);
        self.command_feedback = CommandOutcome::Plot(label).feedback();
    }

    fn selected_document_entry(&mut self) -> Option<NavigationEntry> {
        let snapshot = self.snapshot.as_loaded()?;
        let index = self
            .documents
            .table
            .selected_index()
            .filter(|index| snapshot.documents.get(*index).is_some())
            .or_else(|| {
                let selected_fund_id = snapshot.selected.fund_id.as_deref()?;
                snapshot
                    .documents
                    .iter()
                    .position(|document| document.fund_id == selected_fund_id)
            })
            .or_else(|| (!snapshot.documents.is_empty()).then_some(0))?;
        let document = snapshot.documents.get(index)?;
        self.documents.table.select(index);
        Some(document_navigation_entry(snapshot, document))
    }

    fn go_back(&mut self) -> CommandOutcome {
        match self.navigation.go_back().cloned() {
            Some(entry) => {
                if let Some(snapshot) = self.snapshot.as_loaded_mut() {
                    apply_subject_selection(snapshot, &entry.subject);
                }
                self.page = entry.page;
                CommandOutcome::Navigated(entry.page)
            }
            None => CommandOutcome::Error("no back history".to_owned()),
        }
    }

    fn go_forward(&mut self) -> CommandOutcome {
        match self.navigation.go_forward().cloned() {
            Some(entry) => {
                if let Some(snapshot) = self.snapshot.as_loaded_mut() {
                    apply_subject_selection(snapshot, &entry.subject);
                }
                self.page = entry.page;
                CommandOutcome::Navigated(entry.page)
            }
            None => CommandOutcome::Error("no forward history".to_owned()),
        }
    }

    fn go_home(&mut self) -> CommandOutcome {
        let entry = self.navigation.go_home().clone();
        if let Some(snapshot) = self.snapshot.as_loaded_mut() {
            apply_subject_selection(snapshot, &entry.subject);
        }
        self.page = entry.page;
        CommandOutcome::Navigated(entry.page)
    }

    fn clear_row_overrides(&mut self, listing_id: &str) {
        self.portfolio
            .overrides
            .retain(|position_override| position_override.listing_id != listing_id);
        let provider = self.provider.clone();
        let overrides = self.portfolio.overrides.clone();

        let Some(snapshot) = self.snapshot.as_loaded_mut() else {
            self.command_feedback = "CMD: no data loaded".to_owned();
            return;
        };

        snapshot.positions = provider.load_positions(&snapshot.workspace.id);
        snapshot.portfolio_summary = provider.load_portfolio_summary(&snapshot.workspace.id);

        if !overrides.is_empty() {
            match apply_position_overrides(
                &mut snapshot.positions,
                &snapshot.portfolio_summary.base_currency,
                &overrides,
            ) {
                Ok(summary) => {
                    snapshot.portfolio_summary = summary;
                }
                Err(err) => {
                    self.command_feedback =
                        format!("CMD: clear loaded, override replay failed: {err}");
                    return;
                }
            }
        }

        snapshot.portfolio_tree = build_investable_tree(
            &snapshot.workspace,
            &snapshot.portfolio_summary,
            &snapshot.positions,
            &snapshot.funds,
            &snapshot.holdings,
        );
        self.portfolio.edit_error = None;
        self.command_feedback = "CMD: cleared row overrides".to_owned();
    }

    fn clear_all_overrides(&mut self) -> CommandOutcome {
        self.portfolio.overrides.clear();
        let provider = self.provider.clone();

        let Some(snapshot) = self.snapshot.as_loaded_mut() else {
            return CommandOutcome::Error("no data loaded".to_owned());
        };

        snapshot.positions = provider.load_positions(&snapshot.workspace.id);
        snapshot.portfolio_summary = provider.load_portfolio_summary(&snapshot.workspace.id);
        snapshot.portfolio_tree = build_investable_tree(
            &snapshot.workspace,
            &snapshot.portfolio_summary,
            &snapshot.positions,
            &snapshot.funds,
            &snapshot.holdings,
        );
        self.portfolio.edit_error = None;
        CommandOutcome::Cleared
    }

    #[allow(clippy::too_many_arguments)]
    fn render_loaded_page(
        ui: &mut egui::Ui,
        snapshot: &mut DashboardSnapshot,
        provider: &MockDataProvider,
        page: &mut Page,
        add_instrument_state: &mut AddInstrumentState,
        alerts_state: &mut AlertsState,
        portfolio_state: &mut PortfolioState,
        hierarchy_state: &mut HierarchyState,
        charts_state: &mut ChartPanelState,
        etfs_state: &mut EtfsState,
        dividends_state: &mut DividendsState,
        documents_state: &mut DocumentsState,
        fund_detail_state: &mut FundDetailState,
        holdings_state: &mut HoldingsState,
        jobs_state: &mut JobsState,
        curves_state: &mut CurvesState,
        compare_state: &mut CompareState,
        spreads_state: &mut SpreadsState,
        search_state: &mut SearchState,
        settings_state: &mut SettingsState,
        layout_state: &mut LayoutState,
        selected_workspace_id: &mut String,
        mock_job_message: &mut Option<String>,
        storage_summary: Option<&StorageSummary>,
    ) -> Option<AppAction> {
        match *page {
            Page::Portfolio => {
                if let Some(action) = portfolio::render(
                    ui,
                    &snapshot.workspace,
                    &mut snapshot.portfolio_summary,
                    &mut snapshot.positions,
                    &mut snapshot.selected,
                    portfolio_state,
                ) {
                    return Some(match action {
                        portfolio::PortfolioAction::OpenPosition {
                            subject,
                            label,
                            breadcrumbs,
                        } => AppAction::Open(
                            NavigationEntry::new(subject, label, Page::FundDetail)
                                .with_breadcrumbs(breadcrumbs),
                        ),
                        portfolio::PortfolioAction::Plot(request) => AppAction::Plot(request),
                        portfolio::PortfolioAction::ClearRowOverrides { listing_id } => {
                            AppAction::ClearRowOverrides(listing_id)
                        }
                        portfolio::PortfolioAction::Navigate(page) => AppAction::Navigate(page),
                        portfolio::PortfolioAction::Feedback(message) => {
                            AppAction::Feedback(message)
                        }
                    });
                }
            }
            Page::Etfs => {
                if let Some(action) =
                    etfs::render(ui, &snapshot.funds, &mut snapshot.selected, etfs_state)
                {
                    return match action {
                        etfs::EtfsAction::OpenDetail => {
                            selected_navigation_entry(snapshot, Page::FundDetail)
                                .map(AppAction::Open)
                        }
                        etfs::EtfsAction::Plot(request) => Some(AppAction::Plot(request)),
                        etfs::EtfsAction::Navigate(page) => Some(AppAction::Navigate(page)),
                        etfs::EtfsAction::Feedback(message) => Some(AppAction::Feedback(message)),
                    };
                }
            }
            Page::Hierarchy => {
                if let Some(action) = hierarchy_page::render(
                    ui,
                    &snapshot.portfolio_tree,
                    &snapshot.portfolio_summary.base_currency,
                    hierarchy_state,
                ) {
                    return Some(match action {
                        hierarchy_page::HierarchyAction::Open {
                            subject,
                            label,
                            page,
                            breadcrumbs,
                        } => AppAction::Open(
                            NavigationEntry::new(subject, label, page)
                                .with_breadcrumbs(breadcrumbs),
                        ),
                        hierarchy_page::HierarchyAction::Plot(request) => AppAction::Plot(request),
                    });
                }
            }
            Page::FundDetail => {
                if let Some(action) = fund_detail::render(ui, snapshot, fund_detail_state) {
                    return Some(match action {
                        fund_detail::FundDetailAction::Plot(request) => AppAction::Plot(request),
                    });
                }
            }
            Page::Charts => {
                if let Some(action) = charts_page::render(ui, charts_state, snapshot) {
                    return Some(match action {
                        charts_page::ChartPageAction::OpenSubject { subject, label } => {
                            let page = page_for_subject(&subject);
                            AppAction::Open(
                                NavigationEntry::new(subject, label.clone(), page)
                                    .with_breadcrumbs(vec![snapshot.workspace.name.clone(), label]),
                            )
                        }
                        charts_page::ChartPageAction::Feedback(message) => {
                            AppAction::Feedback(message)
                        }
                    });
                }
            }
            Page::AddInstrument => {
                if add_instrument::render(
                    ui,
                    add_instrument_state,
                    provider,
                    &mut snapshot.selected,
                ) && let Some(entry) = selected_navigation_entry(snapshot, Page::FundDetail)
                {
                    return Some(AppAction::Open(entry));
                }
            }
            Page::Dividends => {
                dividends::render(
                    ui,
                    &snapshot.distributions,
                    &snapshot.portfolio_summary,
                    &snapshot.funds,
                    &mut snapshot.selected,
                    dividends_state,
                );
            }
            Page::Holdings => {
                if holdings::render(
                    ui,
                    &snapshot.holdings,
                    &snapshot.funds,
                    &mut snapshot.selected,
                    holdings_state,
                ) && let Some(entry) = selected_navigation_entry(snapshot, Page::FundDetail)
                {
                    return Some(AppAction::Open(entry));
                }
            }
            Page::Exposure => {
                exposure::render(ui, &snapshot.exposures);
            }
            Page::Alerts => {
                alerts::render(
                    ui,
                    &mut snapshot.alerts,
                    &snapshot.funds,
                    &mut snapshot.selected,
                    alerts_state,
                );
            }
            Page::Documents => {
                if let Some(action) = documents::render(
                    ui,
                    &snapshot.documents,
                    &snapshot.funds,
                    &mut snapshot.selected,
                    documents_state,
                ) {
                    return map_document_action(snapshot, action);
                }
            }
            Page::DocumentViewer => {
                if let Some(action) = documents::render_viewer(
                    ui,
                    &snapshot.documents,
                    &snapshot.funds,
                    documents_state,
                ) {
                    return map_document_action(snapshot, action);
                }
            }
            Page::Jobs => {
                jobs::render(
                    ui,
                    &snapshot.scheduled_jobs,
                    &snapshot.job_runs,
                    mock_job_message,
                    jobs_state,
                );
            }
            Page::Analytics => {
                if let Some(action) = analytics::render(ui, snapshot, &portfolio_state.overrides) {
                    return Some(match action {
                        analytics::AnalyticsAction::ClearRowOverrides { listing_id } => {
                            AppAction::ClearRowOverrides(listing_id)
                        }
                    });
                }
            }
            Page::Curves => {
                curves::render(ui, curves_state);
            }
            Page::Compare => {
                if let Some(action) =
                    compare::render(ui, compare_state, &snapshot.funds, &snapshot.holdings)
                {
                    return Some(match action {
                        compare::CompareAction::PlotComparison(request) => AppAction::Plot(request),
                    });
                }
            }
            Page::Spreads => {
                spreads::render(ui, spreads_state, &snapshot.funds);
            }
            Page::Diffs => {
                diffs::render(ui);
            }
            Page::Search => {
                if let Some(action) = search::render(ui, snapshot, search_state) {
                    return map_search_action(snapshot, action);
                }
            }
            Page::Settings => {
                if let Some(action) = settings::render(
                    ui,
                    settings_state,
                    layout_state,
                    &snapshot.workspaces,
                    selected_workspace_id,
                    storage_summary,
                ) {
                    return Some(AppAction::Feedback(settings_action_feedback(&action)));
                }
            }
        }
        None
    }

    fn execute_command(&mut self) {
        let input = self.command_input.trim().to_owned();
        self.command_history.push(&input);
        self.show_command_help = false;

        let action = self
            .snapshot
            .as_loaded()
            .map(|snapshot| match_command(&input, &snapshot.funds))
            .unwrap_or_else(|| match_command(&input, &[]));

        let outcome = self.apply_command_action(action);
        if matches!(outcome, CommandOutcome::NoMatch(_)) {
            self.show_command_help = true;
        }
        self.command_feedback = outcome.feedback();
    }

    fn apply_command_action(&mut self, action: CommandAction) -> CommandOutcome {
        match action {
            CommandAction::Navigate(page) => {
                self.page = page;
                CommandOutcome::Navigated(page)
            }
            CommandAction::Search(query) => {
                self.search.set_query_now(query.clone());
                self.page = Page::Search;
                CommandOutcome::Search(query)
            }
            CommandAction::SelectInstrument {
                fund_id,
                listing_id,
            } => {
                let (ticker, entry) = {
                    let Some(snapshot) = self.snapshot.as_loaded_mut() else {
                        return CommandOutcome::Error("no data loaded".to_owned());
                    };
                    let ticker = selection_label(snapshot, &fund_id, listing_id.as_deref());
                    select_in_snapshot(snapshot, fund_id.clone(), listing_id.clone());
                    let entry = selected_navigation_entry(snapshot, Page::FundDetail);
                    (ticker, entry)
                };
                if let Some(entry) = entry {
                    self.open_navigation_entry(entry);
                } else {
                    self.page = Page::FundDetail;
                }
                CommandOutcome::SelectedInstrument {
                    ticker,
                    fund_id,
                    listing_id,
                }
            }
            CommandAction::Compare {
                left_fund_id,
                right_fund_id,
            } => {
                let (left, right, entry) = {
                    let Some(snapshot) = self.snapshot.as_loaded_mut() else {
                        return CommandOutcome::Error("no data loaded".to_owned());
                    };
                    let left = selection_label(snapshot, &left_fund_id, None);
                    let right = selection_label(snapshot, &right_fund_id, None);
                    select_in_snapshot(snapshot, left_fund_id.clone(), None);
                    let entry = NavigationEntry::new(
                        AnalysisSubject::Fund(left_fund_id.clone()),
                        format!("Compare {left} {right}"),
                        Page::Compare,
                    )
                    .with_breadcrumbs(vec![
                        snapshot.workspace.name.clone(),
                        format!("Compare {left} {right}"),
                    ]);
                    (left, right, entry)
                };
                self.compare.left_fund_id = left_fund_id.clone();
                self.compare.right_fund_id = right_fund_id;
                self.page = Page::Compare;
                self.navigation.open(entry);
                CommandOutcome::Compare { left, right }
            }
            CommandAction::Spread {
                left_fund_id,
                right_fund_id,
                plot,
            } => {
                let (left, right, plot_request) = {
                    let Some(snapshot) = self.snapshot.as_loaded() else {
                        return CommandOutcome::Error("no data loaded".to_owned());
                    };
                    let left = selection_label(snapshot, &left_fund_id, None);
                    let right = selection_label(snapshot, &right_fund_id, None);
                    let mut request = compare::plot_comparison_request(
                        &snapshot.funds,
                        &left_fund_id,
                        &right_fund_id,
                    );
                    if let Some(request) = request.as_mut() {
                        request.label = format!("Spread {left} - {right} Price");
                    }
                    (left, right, request)
                };

                if plot {
                    let Some(request) = plot_request else {
                        return CommandOutcome::Error("spread plot subject unavailable".to_owned());
                    };
                    self.open_plot(request);
                } else {
                    spreads::set_spread(&mut self.spreads, left_fund_id, right_fund_id);
                    self.page = Page::Spreads;
                }

                CommandOutcome::Spread { left, right, plot }
            }
            CommandAction::Diff {
                fund_id,
                listing_id,
                topic,
            } => {
                if let Some(fund_id) = fund_id
                    && let Some(snapshot) = self.snapshot.as_loaded_mut()
                {
                    select_in_snapshot(snapshot, fund_id, listing_id);
                }
                self.page = Page::Diffs;
                CommandOutcome::Diff(if topic.is_empty() {
                    "instrument".to_owned()
                } else {
                    topic
                })
            }
            CommandAction::PlotSubject {
                subject,
                series_kind,
                overlay_series_kinds,
                comparison_subjects,
                label,
            } => {
                let mut request = PlotRequest::new(subject, series_kind, label.clone());
                for overlay in overlay_series_kinds {
                    request = request.with_overlay(overlay);
                }
                for comparison in comparison_subjects {
                    request = request.with_comparison(comparison);
                }
                self.open_plot(request);
                CommandOutcome::Plot(label)
            }
            CommandAction::OverlaySubject {
                subject,
                series_kind,
                label,
            } => {
                if self.charts.active_plot.is_none() {
                    self.open_plot(PlotRequest::new(subject, series_kind, label.clone()));
                    return CommandOutcome::Plot(label);
                }
                self.charts.add_comparison_subject(subject);
                self.page = Page::Charts;
                CommandOutcome::Plot(format!("overlay {label}"))
            }
            CommandAction::PlotSelected {
                series_kind,
                overlay_series_kinds,
            } => {
                let Some(snapshot) = self.snapshot.as_loaded() else {
                    return CommandOutcome::Error("no data loaded".to_owned());
                };
                let label = selected_plot_label(snapshot, series_kind);
                let Some(mut request) = crate::charts::plot_request_from_selected(
                    &snapshot.selected,
                    series_kind,
                    label,
                ) else {
                    return CommandOutcome::Error("no selected instrument".to_owned());
                };
                for overlay in overlay_series_kinds {
                    request = request.with_overlay(overlay);
                }
                let feedback_label = request.label.clone();
                self.open_plot(request);
                CommandOutcome::Plot(feedback_label)
            }
            CommandAction::PlotActive => {
                let Some(request) = self.active_plot_request() else {
                    return CommandOutcome::Error("no active subject".to_owned());
                };
                let label = request.label.clone();
                self.open_plot(request);
                CommandOutcome::Plot(label)
            }
            CommandAction::PlotPortfolio { series_kind } => {
                let Some(snapshot) = self.snapshot.as_loaded() else {
                    return CommandOutcome::Error("no data loaded".to_owned());
                };
                let request = PlotRequest::new(
                    AnalysisSubject::WorkspacePortfolio(snapshot.workspace.id.clone()),
                    series_kind,
                    format!("{} {}", snapshot.workspace.name, series_kind.as_str()),
                );
                let label = request.label.clone();
                self.open_plot(request);
                CommandOutcome::Plot(label)
            }
            CommandAction::RunJob(job_name) => {
                self.page = Page::Jobs;
                let message = format!("QUEUED mock job {job_name}");
                self.mock_job_message = Some(message);
                CommandOutcome::RunJob(job_name)
            }
            CommandAction::AddInstrument(symbol) => {
                self.add_instrument.symbol = symbol.clone();
                self.add_instrument.result = None;
                self.page = Page::AddInstrument;
                CommandOutcome::AddInstrument(symbol)
            }
            CommandAction::ShowHelp => {
                self.show_command_help = true;
                CommandOutcome::Help
            }
            CommandAction::ShowLegend => {
                self.show_status_legend = true;
                CommandOutcome::Legend
            }
            CommandAction::ShowSources => {
                let summary = self
                    .active_source_summary()
                    .unwrap_or_else(|| "no active source context".to_owned());
                CommandOutcome::Source(summary)
            }
            CommandAction::CopyActive => {
                let Some(payload) = self.copy_active_payload() else {
                    return CommandOutcome::Error("nothing active to copy".to_owned());
                };
                self.copy_to_clipboard(payload)
            }
            CommandAction::CopySelected => {
                let Some(payload) = self.copy_selected_payload() else {
                    return CommandOutcome::Error("nothing selected to copy".to_owned());
                };
                self.copy_to_clipboard(payload)
            }
            CommandAction::ZoomIn => {
                self.settings.zoom_in();
                self.egui_ctx.set_zoom_factor(self.settings.zoom_factor);
                CommandOutcome::Zoom(self.settings.zoom_percent())
            }
            CommandAction::ZoomOut => {
                self.settings.zoom_out();
                self.egui_ctx.set_zoom_factor(self.settings.zoom_factor);
                CommandOutcome::Zoom(self.settings.zoom_percent())
            }
            CommandAction::ZoomReset => {
                self.settings.reset_zoom();
                self.egui_ctx.set_zoom_factor(self.settings.zoom_factor);
                CommandOutcome::Zoom(self.settings.zoom_percent())
            }
            CommandAction::ShowOverrides => {
                self.page = Page::Analytics;
                CommandOutcome::Navigated(Page::Analytics)
            }
            CommandAction::ClearOverrides => self.clear_all_overrides(),
            CommandAction::ClearSelectedOverrides => {
                let listing_id = self
                    .snapshot
                    .as_loaded()
                    .and_then(|snapshot| snapshot.selected.listing_id.clone());
                if let Some(listing_id) = listing_id {
                    self.clear_row_overrides(&listing_id);
                    CommandOutcome::Cleared
                } else {
                    CommandOutcome::Error("no selected row override".to_owned())
                }
            }
            CommandAction::ClearOverlays => {
                if self.charts.clear_overlays() {
                    self.page = Page::Charts;
                    CommandOutcome::Cleared
                } else {
                    CommandOutcome::Error("no overlays to clear".to_owned())
                }
            }
            CommandAction::Diagnostics => {
                self.page = Page::Analytics;
                CommandOutcome::Navigated(Page::Analytics)
            }
            CommandAction::Clear => {
                self.command_input.clear();
                self.show_command_help = false;
                self.show_status_legend = false;
                CommandOutcome::Cleared
            }
            CommandAction::Refresh => {
                self.refresh_data();
                CommandOutcome::Refreshed
            }
            CommandAction::Back => self.go_back(),
            CommandAction::Forward => self.go_forward(),
            CommandAction::Home => self.go_home(),
            CommandAction::Drilldown => {
                let Some(snapshot) = self.snapshot.as_loaded() else {
                    return CommandOutcome::Error("no data loaded".to_owned());
                };
                let Some(entry) = selected_navigation_entry(snapshot, Page::FundDetail) else {
                    return CommandOutcome::Error("no selected instrument".to_owned());
                };
                self.open_navigation_entry(entry);
                CommandOutcome::Navigated(Page::FundDetail)
            }
            CommandAction::ToggleInspector => {
                self.layout.show_inspector = !self.layout.show_inspector;
                CommandOutcome::Toggled("inspector", self.layout.show_inspector)
            }
            CommandAction::ToggleNav => {
                self.layout.show_left_navigation = !self.layout.show_left_navigation;
                CommandOutcome::Toggled("left navigation", self.layout.show_left_navigation)
            }
            CommandAction::ToggleContext => {
                self.layout.show_context_strip = !self.layout.show_context_strip;
                CommandOutcome::Toggled("context strip", self.layout.show_context_strip)
            }
            CommandAction::ToggleStatus => {
                self.layout.show_status_bar = !self.layout.show_status_bar;
                CommandOutcome::Toggled("status bar", self.layout.show_status_bar)
            }
            CommandAction::OpenSelected => {
                let Some(snapshot) = self.snapshot.as_loaded() else {
                    return CommandOutcome::Error("no data loaded".to_owned());
                };
                if let Some(entry) = selected_navigation_entry(snapshot, Page::FundDetail) {
                    self.open_navigation_entry(entry);
                    CommandOutcome::Navigated(Page::FundDetail)
                } else {
                    CommandOutcome::Error("no selected instrument".to_owned())
                }
            }
            CommandAction::OpenActive => {
                let Some(active) = self.active_subject_context() else {
                    return CommandOutcome::Error("no active subject".to_owned());
                };
                let page = page_for_subject(&active.subject);
                self.open_navigation_entry(
                    NavigationEntry::new(active.subject, active.label.clone(), page)
                        .with_breadcrumbs(vec![active.label]),
                );
                CommandOutcome::Navigated(page)
            }
            CommandAction::OpenDocument => {
                let Some(entry) = self.selected_document_entry() else {
                    return CommandOutcome::Error("no selected document".to_owned());
                };
                self.open_navigation_entry(entry);
                CommandOutcome::Navigated(Page::DocumentViewer)
            }
            CommandAction::NoMatch(query) => CommandOutcome::NoMatch(query),
            CommandAction::Empty => CommandOutcome::Empty,
        }
    }
}

fn select_in_snapshot(
    snapshot: &mut DashboardSnapshot,
    fund_id: String,
    listing_id: Option<String>,
) {
    if let Some(listing_id) = listing_id {
        snapshot.selected.select_listing(fund_id, listing_id);
    } else {
        let first_listing_id = snapshot
            .find_fund_by_id(&fund_id)
            .and_then(|fund| fund.listings.first())
            .map(|listing| listing.id.clone());
        if let Some(listing_id) = first_listing_id {
            snapshot.selected.select_listing(fund_id, listing_id);
        } else {
            snapshot.selected.select_fund(fund_id);
        }
    }
}

fn apply_subject_selection(snapshot: &mut DashboardSnapshot, subject: &AnalysisSubject) {
    match subject {
        AnalysisSubject::Fund(fund_id) => {
            select_in_snapshot(snapshot, fund_id.clone(), None);
        }
        AnalysisSubject::FundListing {
            fund_id,
            listing_id,
        } => {
            select_in_snapshot(snapshot, fund_id.clone(), Some(listing_id.clone()));
        }
        AnalysisSubject::WorkspacePortfolio(_)
        | AnalysisSubject::Holding { .. }
        | AnalysisSubject::Cash(_)
        | AnalysisSubject::SyntheticModel(_) => {}
    }
}

fn home_navigation_entry(workspace: &Workspace) -> NavigationEntry {
    NavigationEntry::new(
        AnalysisSubject::WorkspacePortfolio(workspace.id.clone()),
        workspace.name.clone(),
        Page::Portfolio,
    )
}

fn page_for_subject(subject: &AnalysisSubject) -> Page {
    match subject {
        AnalysisSubject::WorkspacePortfolio(_) => Page::Portfolio,
        AnalysisSubject::Fund(_)
        | AnalysisSubject::FundListing { .. }
        | AnalysisSubject::Holding { .. }
        | AnalysisSubject::Cash(_)
        | AnalysisSubject::SyntheticModel(_) => Page::FundDetail,
    }
}

fn selected_navigation_entry(snapshot: &DashboardSnapshot, page: Page) -> Option<NavigationEntry> {
    let fund_id = snapshot.selected.fund_id.clone()?;
    let listing_id = snapshot.selected.listing_id.clone();
    let label = selection_label(snapshot, &fund_id, listing_id.as_deref());
    let subject = match listing_id {
        Some(listing_id) => AnalysisSubject::FundListing {
            fund_id,
            listing_id,
        },
        None => AnalysisSubject::Fund(fund_id),
    };

    Some(
        NavigationEntry::new(subject, label.clone(), page)
            .with_breadcrumbs(vec![snapshot.workspace.name.clone(), label]),
    )
}

fn document_navigation_entry(
    snapshot: &DashboardSnapshot,
    document: &crate::domain::DocumentSnapshot,
) -> NavigationEntry {
    let label = format!("{} {}", document.ticker, document.document_type);
    NavigationEntry::new(
        AnalysisSubject::Fund(document.fund_id.clone()),
        label.clone(),
        Page::DocumentViewer,
    )
    .with_breadcrumbs(vec![
        snapshot.workspace.name.clone(),
        "Documents".to_owned(),
        label,
    ])
}

fn map_document_action(
    snapshot: &DashboardSnapshot,
    action: documents::DocumentsAction,
) -> Option<AppAction> {
    match action {
        documents::DocumentsAction::OpenDocument {
            fund_id,
            ticker,
            document_type,
        } => {
            let document = snapshot.documents.iter().find(|document| {
                document.fund_id == fund_id
                    && document.ticker == ticker
                    && document.document_type == document_type
            })?;
            Some(AppAction::Open(document_navigation_entry(
                snapshot, document,
            )))
        }
        documents::DocumentsAction::Back => Some(AppAction::Back),
        documents::DocumentsAction::ShowChanges => Some(AppAction::Navigate(Page::Diffs)),
        documents::DocumentsAction::Feedback(message) => Some(AppAction::Feedback(message)),
    }
}

fn map_search_action(
    snapshot: &DashboardSnapshot,
    action: search::SearchAction,
) -> Option<AppAction> {
    match action {
        search::SearchAction::Open(result) => {
            if result.result_type == search::SearchResultType::Document {
                return result.row_index.map(AppAction::OpenDocumentIndex);
            }
            Some(AppAction::Open(
                NavigationEntry::new(
                    result.subject.clone(),
                    result.label.clone(),
                    result.target_page,
                )
                .with_breadcrumbs(vec![
                    snapshot.workspace.name.clone(),
                    "Search".to_owned(),
                    result.label,
                ]),
            ))
        }
        search::SearchAction::MakeActive(result) => Some(AppAction::MakeActive {
            subject: result.subject,
            label: result.label,
        }),
        search::SearchAction::Plot(request) => Some(AppAction::Plot(request)),
        search::SearchAction::Copy { label, text } => Some(AppAction::Copy { label, text }),
        search::SearchAction::ShowSource(message) => {
            Some(AppAction::Feedback(format!("SOURCE: {message}")))
        }
    }
}

fn settings_action_feedback(action: &settings::SettingsAction) -> String {
    match action {
        settings::SettingsAction::ThemeChanged(theme) => {
            format!("SETTINGS: theme changed to {}", theme.as_str())
        }
        settings::SettingsAction::DensityChanged(density) => {
            format!("SETTINGS: density changed to {}", density.as_str())
        }
        settings::SettingsAction::SourcePolicyChanged(policy) => {
            format!("SETTINGS: source policy {}", policy.label())
        }
        settings::SettingsAction::ZoomChanged(percent) => {
            format!("VIEW: zoom {percent}%")
        }
        settings::SettingsAction::StoragePathCopied(label) => {
            format!("COPIED: storage {label}")
        }
        settings::SettingsAction::PendingApplied => "SETTINGS: saved".to_owned(),
        settings::SettingsAction::PendingReverted => "SETTINGS: reverted".to_owned(),
    }
}

fn selected_plot_label(snapshot: &DashboardSnapshot, series_kind: TimeSeriesKind) -> String {
    snapshot
        .selected
        .fund_id
        .as_deref()
        .map(|fund_id| selection_label(snapshot, fund_id, snapshot.selected.listing_id.as_deref()))
        .map(|label| format!("{label} {}", series_kind.as_str()))
        .unwrap_or_else(|| format!("Selected {}", series_kind.as_str()))
}

fn selection_label(
    snapshot: &DashboardSnapshot,
    fund_id: &str,
    listing_id: Option<&str>,
) -> String {
    listing_id
        .and_then(|listing_id| {
            snapshot
                .funds
                .iter()
                .flat_map(|fund| fund.listings.iter())
                .find(|listing| listing.id == listing_id)
                .map(|listing| listing.ticker.clone())
        })
        .or_else(|| {
            snapshot
                .find_fund_by_id(fund_id)
                .and_then(|fund| fund.listings.first())
                .map(|listing| listing.ticker.clone())
        })
        .or_else(|| {
            snapshot
                .find_fund_by_id(fund_id)
                .map(|fund| fund.name.clone())
        })
        .unwrap_or_else(|| fund_id.to_owned())
}

fn active_from_selected(snapshot: &DashboardSnapshot) -> Option<SubjectContext> {
    let fund_id = snapshot.selected.fund_id.clone()?;
    let listing_id = snapshot.selected.listing_id.clone();
    let label = selection_label(snapshot, &fund_id, listing_id.as_deref());
    let subject = match listing_id {
        Some(listing_id) => AnalysisSubject::FundListing {
            fund_id,
            listing_id,
        },
        None => AnalysisSubject::Fund(fund_id),
    };
    Some(SubjectContext {
        subject,
        label,
        tooltip: snapshot.selected_subject_tooltip(),
    })
}

fn selected_subject_payload(snapshot: &DashboardSnapshot) -> Option<CopyPayload> {
    if snapshot.selected.is_empty() {
        return None;
    }
    let label = snapshot.selected_subject_label();
    Some(CopyPayload::new(label.clone(), label))
}

fn portfolio_row_copy_text(position: &crate::domain::Position, base_currency: &str) -> String {
    [
        position.ticker.clone(),
        position.isin.clone(),
        position.name.clone(),
        crate::format::fmt_money(base_currency, position.market_value),
        crate::format::fmt_percent(position.portfolio_weight_pct),
        crate::format::fmt_source(&position.source),
    ]
    .join("\t")
}

fn fund_row_copy_text(fund: &crate::domain::Fund) -> String {
    let tickers = fund
        .listings
        .iter()
        .map(|listing| listing.ticker.as_str())
        .collect::<Vec<_>>()
        .join("/");
    [
        tickers,
        fund.isin.clone(),
        fund.name.clone(),
        fund.provider.clone(),
        crate::format::fmt_source(&fund.source),
    ]
    .join("\t")
}

fn document_row_copy_text(document: &crate::domain::DocumentSnapshot) -> String {
    [
        document.ticker.clone(),
        document.document_type.clone(),
        document.latest_date.clone(),
        crate::format::fmt_status(&document.status),
        documents::document_mock_uri(document),
        document.content_hash_change.clone(),
    ]
    .join("\t")
}

fn job_run_copy_text(run: &crate::domain::JobRun) -> String {
    [
        run.id.clone(),
        run.job_type.clone(),
        run.status.as_str().to_owned(),
        run.started.clone(),
        run.finished.clone().unwrap_or_else(|| "-".to_owned()),
        run.message.clone(),
    ]
    .join("\t")
}

fn scheduled_job_copy_text(job: &crate::domain::ScheduledJob) -> String {
    [
        job.name.clone(),
        job.job_type.clone(),
        job.cron_schedule.clone(),
        job.last_run.clone(),
        job.next_run.clone(),
        crate::pages::bool_text(job.active).to_owned(),
    ]
    .join("\t")
}

fn data_kind_for_series(series_kind: TimeSeriesKind) -> DataKind {
    match series_kind {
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

fn consume_shortcut(ctx: &egui::Context, key: egui::Key) -> bool {
    let shortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, key);
    ctx.input_mut(|input| input.consume_shortcut(&shortcut))
}

fn status_legend_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("FRESH", "data is current enough for display"),
        ("STALE", "data needs refresh"),
        ("PENDING", "resolver/backfill pending"),
        ("FAILED", "job/source failed"),
        ("MOCK", "local mock data"),
        ("SEED", "seed data loaded at startup"),
        ("EST", "estimated or computed locally"),
        ("MANUAL", "manually overridden"),
        ("CONFLICT", "multiple sources disagree"),
        ("AMBIG", "ambiguous identifier resolution"),
        ("MISSING", "expected field missing"),
        ("QUEUED", "mock job is waiting to run"),
        ("RUNNING", "job or refresh active"),
        ("DONE", "job completed"),
        ("DERIVED", "computed from effective inputs"),
        ("SRC: seed", "seeded local fixture"),
        ("SRC: mock", "mock-only local provider"),
        ("SRC: issuer", "issuer/provider-originated mock field"),
        ("SRC: stooq", "market price source placeholder"),
        ("SRC: manual", "local manual override"),
        ("SRC: derived", "computed locally from effective data"),
    ]
}

#[derive(Clone, Debug, Default, PartialEq)]
struct AppPreferences {
    selected_workspace_id: Option<String>,
    active_page: Option<Page>,
    show_left_navigation: Option<bool>,
    show_inspector: Option<bool>,
    show_context_strip: Option<bool>,
    show_status_bar: Option<bool>,
    density: Option<settings::DensityPreference>,
    theme: Option<settings::ThemePreference>,
    source_policy: Option<SourcePolicy>,
    zoom_factor: Option<f32>,
    base_currency: Option<String>,
    refresh_interval_minutes: Option<u32>,
    api_base_url: Option<String>,
    api_auth_mode: Option<AuthMode>,
    workspace_header_value: Option<String>,
}

impl AppPreferences {
    fn load(storage: Option<&dyn eframe::Storage>) -> Option<Self> {
        storage
            .and_then(|storage| storage.get_string(PREFERENCES_KEY))
            .map(|encoded| Self::decode(&encoded))
    }

    fn load_from_storage(
        storage: &StorageManager,
    ) -> Result<Option<Self>, crate::storage::StorageError> {
        let settings = storage.load_settings()?;
        let ui_state = storage.load_ui_state()?;
        Ok(Self::from_storage_documents(settings, ui_state))
    }

    fn from_storage_documents(
        settings: Option<StoredAppSettings>,
        ui_state: Option<StoredUiState>,
    ) -> Option<Self> {
        if settings.is_none() && ui_state.is_none() {
            return None;
        }

        let mut preferences = Self::default();
        if let Some(settings) = settings {
            preferences.theme = settings
                .theme
                .as_deref()
                .and_then(settings::ThemePreference::from_str);
            preferences.density = settings
                .density
                .as_deref()
                .and_then(settings::DensityPreference::from_str);
            preferences.zoom_factor = settings.zoom_factor;
            preferences.source_policy = settings
                .source_policy
                .as_deref()
                .and_then(SourcePolicy::decode);
            preferences.base_currency = settings.base_currency;
            preferences.refresh_interval_minutes = settings.refresh_interval_minutes;
            preferences.api_base_url = settings.api_base_url;
            preferences.api_auth_mode = settings
                .api_auth_mode
                .as_deref()
                .and_then(auth_mode_from_str);
            preferences.workspace_header_value = settings.workspace_header_value;
        }
        if let Some(ui_state) = ui_state {
            preferences.selected_workspace_id = ui_state.selected_workspace_id;
            preferences.active_page = ui_state.last_active_page.as_deref().and_then(page_from_key);
            preferences.show_left_navigation = ui_state.show_left_navigation;
            preferences.show_inspector = ui_state.show_inspector;
            preferences.show_context_strip = ui_state.show_context_strip;
            preferences.show_status_bar = ui_state.show_status_bar;
        }

        Some(preferences)
    }

    fn from_state(
        selected_workspace_id: &str,
        layout: &LayoutState,
        settings: &SettingsState,
        active_page: Page,
    ) -> Self {
        Self {
            selected_workspace_id: Some(selected_workspace_id.to_owned()),
            active_page: Some(active_page),
            show_left_navigation: Some(layout.show_left_navigation),
            show_inspector: Some(layout.show_inspector),
            show_context_strip: Some(layout.show_context_strip),
            show_status_bar: Some(layout.show_status_bar),
            density: Some(settings.density),
            theme: Some(settings.theme),
            source_policy: Some(settings.source_policy.clone()),
            zoom_factor: Some(settings.zoom_factor),
            base_currency: Some(settings.base_currency.clone()),
            refresh_interval_minutes: Some(settings.refresh_interval_minutes),
            api_base_url: Some(settings.api_config.base_url.clone()),
            api_auth_mode: Some(settings.api_config.auth_mode),
            workspace_header_value: Some(settings.api_config.workspace_header_value.clone()),
        }
    }

    fn apply(&self, settings: &mut SettingsState, layout: &mut LayoutState) {
        if let Some(show_left_navigation) = self.show_left_navigation {
            layout.show_left_navigation = show_left_navigation;
        }
        if let Some(show_inspector) = self.show_inspector {
            layout.show_inspector = show_inspector;
        }
        if let Some(show_context_strip) = self.show_context_strip {
            layout.show_context_strip = show_context_strip;
        }
        if let Some(show_status_bar) = self.show_status_bar {
            layout.show_status_bar = show_status_bar;
        }
        if let Some(density) = self.density {
            settings.density = density;
        }
        if let Some(theme) = self.theme {
            settings.theme = theme;
        }
        if let Some(source_policy) = self.source_policy.clone() {
            settings.source_policy = source_policy;
        }
        if let Some(zoom_factor) = self.zoom_factor {
            settings.set_zoom_factor(zoom_factor);
        }
        if let Some(base_currency) = self.base_currency.as_ref() {
            settings.base_currency.clone_from(base_currency);
            settings.pending_base_currency.clone_from(base_currency);
        }
        if let Some(refresh_interval_minutes) = self.refresh_interval_minutes {
            settings.refresh_interval_minutes = refresh_interval_minutes;
            settings.pending_refresh_interval_minutes = refresh_interval_minutes;
        }
        if let Some(api_base_url) = self.api_base_url.as_ref() {
            settings.api_config.base_url.clone_from(api_base_url);
            settings
                .pending_api_config
                .base_url
                .clone_from(api_base_url);
        }
        if let Some(api_auth_mode) = self.api_auth_mode {
            settings.api_config.auth_mode = api_auth_mode;
            settings.pending_api_config.auth_mode = api_auth_mode;
        }
        if let Some(workspace_header_value) = self.workspace_header_value.as_ref() {
            settings
                .api_config
                .workspace_header_value
                .clone_from(workspace_header_value);
            settings
                .pending_api_config
                .workspace_header_value
                .clone_from(workspace_header_value);
        }
    }

    fn to_storage_documents(&self) -> (StoredAppSettings, StoredUiState) {
        (
            StoredAppSettings {
                theme: self.theme.map(|value| value.as_str().to_owned()),
                density: self.density.map(|value| value.as_str().to_owned()),
                zoom_factor: self.zoom_factor.map(settings::clamp_zoom_factor),
                source_policy: self.source_policy.as_ref().map(SourcePolicy::encode),
                base_currency: self.base_currency.clone(),
                refresh_interval_minutes: self.refresh_interval_minutes,
                api_base_url: self.api_base_url.clone(),
                api_auth_mode: self.api_auth_mode.map(|value| value.as_str().to_owned()),
                workspace_header_value: self.workspace_header_value.clone(),
            },
            StoredUiState {
                selected_workspace_id: self.selected_workspace_id.clone(),
                last_active_page: self.active_page.map(page_to_key).map(str::to_owned),
                show_left_navigation: self.show_left_navigation,
                show_inspector: self.show_inspector,
                show_context_strip: self.show_context_strip,
                show_status_bar: self.show_status_bar,
            },
        )
    }

    fn encode(&self) -> String {
        [
            self.selected_workspace_id
                .as_ref()
                .map(|value| format!("workspace={value}")),
            self.active_page
                .map(|value| format!("page={}", page_to_key(value))),
            self.show_left_navigation
                .map(|value| format!("show_left_navigation={}", encode_bool(value))),
            self.show_inspector
                .map(|value| format!("show_inspector={}", encode_bool(value))),
            self.show_context_strip
                .map(|value| format!("show_context_strip={}", encode_bool(value))),
            self.show_status_bar
                .map(|value| format!("show_status_bar={}", encode_bool(value))),
            self.density
                .map(|value| format!("density={}", value.as_str())),
            self.theme.map(|value| format!("theme={}", value.as_str())),
            self.source_policy
                .as_ref()
                .map(|value| format!("source_policy={}", value.encode())),
            self.zoom_factor
                .map(|value| format!("zoom_factor={:.2}", settings::clamp_zoom_factor(value))),
            self.base_currency
                .as_ref()
                .map(|value| format!("base_currency={value}")),
            self.refresh_interval_minutes
                .map(|value| format!("refresh_interval_minutes={value}")),
            self.api_base_url
                .as_ref()
                .map(|value| format!("api_base_url={value}")),
            self.api_auth_mode
                .map(|value| format!("api_auth_mode={}", value.as_str())),
            self.workspace_header_value
                .as_ref()
                .map(|value| format!("workspace_header_value={value}")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
    }

    fn decode(encoded: &str) -> Self {
        let mut preferences = Self::default();
        for line in encoded.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key {
                "workspace" if !value.trim().is_empty() => {
                    preferences.selected_workspace_id = Some(value.trim().to_owned());
                }
                "page" => {
                    preferences.active_page = page_from_key(value.trim());
                }
                "show_left_navigation" => {
                    preferences.show_left_navigation = decode_bool(value);
                }
                "show_inspector" => {
                    preferences.show_inspector = decode_bool(value);
                }
                "show_context_strip" => {
                    preferences.show_context_strip = decode_bool(value);
                }
                "show_status_bar" => {
                    preferences.show_status_bar = decode_bool(value);
                }
                "density" => {
                    preferences.density = settings::DensityPreference::from_str(value.trim());
                }
                "theme" => {
                    preferences.theme = settings::ThemePreference::from_str(value.trim());
                }
                "source_policy" => {
                    preferences.source_policy = SourcePolicy::decode(value.trim());
                }
                "zoom_factor" => {
                    preferences.zoom_factor = value.trim().parse::<f32>().ok();
                }
                "base_currency" if !value.trim().is_empty() => {
                    preferences.base_currency = Some(value.trim().to_owned());
                }
                "refresh_interval_minutes" => {
                    preferences.refresh_interval_minutes = value.trim().parse::<u32>().ok();
                }
                "api_base_url" if !value.trim().is_empty() => {
                    preferences.api_base_url = Some(value.trim().to_owned());
                }
                "api_auth_mode" => {
                    preferences.api_auth_mode = auth_mode_from_str(value.trim());
                }
                "workspace_header_value" if !value.trim().is_empty() => {
                    preferences.workspace_header_value = Some(value.trim().to_owned());
                }
                _ => {}
            }
        }
        preferences
    }
}

fn encode_bool(value: bool) -> &'static str {
    if value { "1" } else { "0" }
}

fn page_to_key(page: Page) -> &'static str {
    match page {
        Page::Portfolio => "portfolio",
        Page::Etfs => "etfs",
        Page::Hierarchy => "hierarchy",
        Page::FundDetail => "fund_detail",
        Page::Charts => "charts",
        Page::AddInstrument => "add_instrument",
        Page::Dividends => "dividends",
        Page::Holdings => "holdings",
        Page::Exposure => "exposure",
        Page::Alerts => "alerts",
        Page::Documents => "documents",
        Page::DocumentViewer => "document_viewer",
        Page::Jobs => "jobs",
        Page::Analytics => "analytics",
        Page::Curves => "curves",
        Page::Compare => "compare",
        Page::Spreads => "spreads",
        Page::Diffs => "changes",
        Page::Search => "search",
        Page::Settings => "settings",
    }
}

fn page_from_key(value: &str) -> Option<Page> {
    match value {
        "portfolio" => Some(Page::Portfolio),
        "etfs" | "instruments" => Some(Page::Etfs),
        "hierarchy" => Some(Page::Hierarchy),
        "fund_detail" | "fund" => Some(Page::FundDetail),
        "charts" => Some(Page::Charts),
        "add_instrument" | "add" => Some(Page::AddInstrument),
        "dividends" => Some(Page::Dividends),
        "holdings" => Some(Page::Holdings),
        "exposure" => Some(Page::Exposure),
        "alerts" => Some(Page::Alerts),
        "documents" => Some(Page::Documents),
        "document_viewer" => Some(Page::DocumentViewer),
        "jobs" => Some(Page::Jobs),
        "analytics" => Some(Page::Analytics),
        "curves" => Some(Page::Curves),
        "compare" => Some(Page::Compare),
        "spreads" => Some(Page::Spreads),
        "changes" | "diffs" => Some(Page::Diffs),
        "search" => Some(Page::Search),
        "settings" => Some(Page::Settings),
        _ => None,
    }
}

fn auth_mode_from_str(value: &str) -> Option<AuthMode> {
    AuthMode::ALL
        .into_iter()
        .find(|mode| mode.as_str() == value)
}

fn decode_bool(value: &str) -> Option<bool> {
    match value.trim() {
        "1" | "true" | "yes" => Some(true),
        "0" | "false" | "no" => Some(false),
        _ => None,
    }
}

fn command_input_has_focus(ctx: &egui::Context) -> bool {
    ctx.memory(|memory| memory.has_focus(egui::Id::new(COMMAND_INPUT_ID)))
}

fn compact_last_refresh_label(value: &str) -> &str {
    let value = value.trim();
    value
        .strip_suffix(" mock")
        .or_else(|| value.strip_suffix(" MOCK"))
        .or_else(|| value.strip_suffix(" Mock"))
        .unwrap_or(value)
}

impl eframe::App for MimerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_refresh_worker();
        configure_context(
            &self.egui_ctx,
            self.settings.theme,
            self.settings.density,
            self.settings.zoom_factor,
        );
        self.handle_shortcuts(ui);
        let workspace_before = self.selected_workspace_id.clone();

        egui::Panel::top("mimer_menu_bar")
            .exact_size(metrics::MENU_BAR_HEIGHT)
            .show_inside(ui, |ui| self.top_menu_bar(ui));

        egui::Panel::top("mimer_top_toolbar")
            .exact_size(metrics::TOOLBAR_HEIGHT)
            .show_inside(ui, |ui| self.top_toolbar(ui));

        if self.layout.show_context_strip {
            egui::Panel::top("mimer_context_strip")
                .exact_size(metrics::CONTEXT_STRIP_HEIGHT)
                .show_inside(ui, |ui| self.context_strip(ui));
        }

        if self.layout.show_status_bar {
            egui::Panel::bottom("mimer_status_bar")
                .exact_size(metrics::STATUS_BAR_HEIGHT)
                .show_inside(ui, |ui| self.status_bar(ui));
        }

        if self.layout.show_left_navigation {
            egui::Panel::left("mimer_left_navigation")
                .default_size(metrics::LEFT_RAIL_DEFAULT_WIDTH)
                .min_size(metrics::LEFT_RAIL_MIN_WIDTH)
                .max_size(metrics::LEFT_RAIL_MAX_WIDTH)
                .resizable(true)
                .show_separator_line(true)
                .show_inside(ui, |ui| self.left_navigation(ui));
        }

        if self.layout.show_inspector {
            egui::Panel::right("mimer_right_inspector")
                .default_size(metrics::INSPECTOR_DEFAULT_WIDTH)
                .min_size(metrics::INSPECTOR_MIN_WIDTH)
                .max_size(metrics::INSPECTOR_MAX_WIDTH)
                .resizable(true)
                .show_separator_line(true)
                .show_inside(ui, |ui| self.right_inspector(ui));
        }

        egui::CentralPanel::default().show_inside(ui, |ui| {
            self.central_content(ui);
        });

        self.command_help_window(ui.ctx());
        self.status_legend_window(ui.ctx());
        self.about_window(ui.ctx());

        if workspace_before != self.selected_workspace_id {
            self.refresh_data();
        }
        self.schedule_preference_write(ui.ctx());
        configure_context(
            &self.egui_ctx,
            self.settings.theme,
            self.settings.density,
            self.settings.zoom_factor,
        );
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let preferences = AppPreferences::from_state(
            &self.selected_workspace_id,
            &self.layout,
            &self.settings,
            self.page,
        );
        storage.set_string(PREFERENCES_KEY, preferences.encode());
        self.preference_write.set_committed(preferences.clone());
        self.persist_preferences_to_disk(&preferences);
    }
}

fn load_snapshot(
    provider: &impl DataProvider,
    workspace_id: &str,
    selected: SelectedInstrument,
    last_refresh_at: String,
) -> DashboardSnapshot {
    let workspaces = provider.load_workspaces();
    let workspace = select_workspace(&workspaces, workspace_id);
    let portfolio_summary = provider.load_portfolio_summary(&workspace.id);
    let positions = provider.load_positions(&workspace.id);
    let funds = provider.load_funds();
    let distributions = provider.load_distributions();
    let holdings = provider.load_holdings();
    let exposures = provider.load_exposure(&workspace.id);
    let alerts = provider.load_alerts(&workspace.id);
    let documents = provider.load_documents();
    let (scheduled_jobs, job_runs) = provider.load_jobs();
    let portfolio_tree = build_investable_tree(
        &workspace,
        &portfolio_summary,
        &positions,
        &funds,
        &holdings,
    );
    let time_series = provider.load_time_series(&workspace.id);
    let data_status = if portfolio_summary.stale_warning_count > 0 {
        RefreshStatus::Stale
    } else {
        RefreshStatus::Fresh
    };

    DashboardSnapshot {
        workspace,
        workspaces,
        portfolio_summary,
        positions,
        funds,
        distributions,
        holdings,
        exposures,
        alerts,
        documents,
        scheduled_jobs,
        job_runs,
        portfolio_tree,
        time_series,
        selected,
        last_refresh_at,
        data_mode: DataMode::Mock,
        data_status,
    }
}

fn select_workspace(workspaces: &[Workspace], workspace_id: &str) -> Workspace {
    workspaces
        .iter()
        .find(|workspace| workspace.id == workspace_id)
        .cloned()
        .or_else(|| workspaces.first().cloned())
        .unwrap_or_else(|| Workspace {
            id: "workspace-missing".to_owned(),
            name: "No workspace".to_owned(),
            base_currency: "GBP".to_owned(),
        })
}

fn configure_context(
    ctx: &egui::Context,
    theme: settings::ThemePreference,
    density: settings::DensityPreference,
    zoom_factor: f32,
) {
    ctx.set_zoom_factor(settings::clamp_zoom_factor(zoom_factor));
    ctx.set_theme(match theme {
        settings::ThemePreference::System => egui::ThemePreference::System,
        settings::ThemePreference::Light => egui::ThemePreference::Light,
        settings::ThemePreference::Dark => egui::ThemePreference::Dark,
    });
    ctx.all_styles_mut(|style| {
        match density {
            settings::DensityPreference::Compact => {
                style.spacing.item_spacing = egui::vec2(6.0, 3.0);
                style.spacing.button_padding = egui::vec2(5.0, 1.0);
                style.spacing.interact_size = egui::vec2(40.0, 18.0);
            }
            settings::DensityPreference::Comfortable => {
                style.spacing.item_spacing = egui::vec2(8.0, 5.0);
                style.spacing.button_padding = egui::vec2(7.0, 3.0);
                style.spacing.interact_size = egui::vec2(44.0, 22.0);
            }
        }
        style.interaction.tooltip_delay = 0.85;
        style.visuals.striped = true;
    });
}
