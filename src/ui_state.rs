#[derive(Clone, Debug)]
pub struct LayoutState {
    pub show_left_navigation: bool,
    pub show_inspector: bool,
    pub show_context_strip: bool,
    pub show_status_bar: bool,
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            show_left_navigation: true,
            show_inspector: true,
            show_context_strip: true,
            show_status_bar: true,
        }
    }
}

use crate::app_model::SelectedInstrument;
use crate::charts::PlotRequest;
use crate::navigation::NavigationStack;
use crate::pages::Page;

// Future tab/view state. The app currently runs a single view, but these
// structs document the split between global app state and per-view state.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceViewId(pub String);

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct WorkspaceView {
    pub id: WorkspaceViewId,
    pub title: String,
    pub active_page: Page,
    pub navigation: NavigationStack,
    pub selected_subject: SelectedInstrument,
    pub active_plot: Option<PlotRequest>,
    pub table_namespace: String,
}

#[allow(dead_code)]
impl WorkspaceView {
    pub fn single(
        title: impl Into<String>,
        active_page: Page,
        navigation: NavigationStack,
    ) -> Self {
        let title = title.into();
        Self {
            id: WorkspaceViewId("view-main".to_owned()),
            table_namespace: "view-main".to_owned(),
            title,
            active_page,
            navigation,
            selected_subject: SelectedInstrument::default(),
            active_plot: None,
        }
    }

    pub fn is_single_view(&self) -> bool {
        self.id.0 == "view-main"
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct AppModel {
    pub views: Vec<WorkspaceView>,
    pub active_view_id: WorkspaceViewId,
}

#[allow(dead_code)]
impl AppModel {
    pub fn single(view: WorkspaceView) -> Self {
        Self {
            active_view_id: view.id.clone(),
            views: vec![view],
        }
    }

    pub fn active_view(&self) -> Option<&WorkspaceView> {
        self.views
            .iter()
            .find(|view| view.id == self.active_view_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::AnalysisSubject;
    use crate::navigation::NavigationEntry;

    #[test]
    fn app_model_keeps_single_active_workspace_view() {
        let home = NavigationEntry::new(
            AnalysisSubject::WorkspacePortfolio("workspace-main".to_owned()),
            "Main Portfolio",
            Page::Portfolio,
        );
        let view = WorkspaceView::single("Main", Page::Portfolio, NavigationStack::new(home));
        let model = AppModel::single(view);

        assert_eq!(model.views.len(), 1);
        assert!(
            model
                .active_view()
                .is_some_and(WorkspaceView::is_single_view)
        );
    }
}
