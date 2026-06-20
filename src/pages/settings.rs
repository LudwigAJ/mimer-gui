use crate::api::types::{ApiConfig, AuthMode};
use crate::domain::Workspace;
use crate::pages::page_heading;
use crate::ui_state::LayoutState;
use eframe::egui;

#[derive(Clone, Debug)]
pub struct SettingsState {
    pub api_config: ApiConfig,
    pub base_currency: String,
    pub refresh_interval_minutes: u32,
    pub density: DensityPreference,
    pub theme: ThemePreference,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            api_config: ApiConfig::default(),
            base_currency: "GBP".to_owned(),
            refresh_interval_minutes: 15,
            density: DensityPreference::Compact,
            theme: ThemePreference::System,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DensityPreference {
    Compact,
    Comfortable,
}

impl DensityPreference {
    const ALL: [Self; 2] = [Self::Compact, Self::Comfortable];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
        }
    }

    pub(crate) fn from_str(value: &str) -> Option<Self> {
        match value {
            "compact" => Some(Self::Compact),
            "comfortable" => Some(Self::Comfortable),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemePreference {
    System,
    Light,
    Dark,
}

impl ThemePreference {
    const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub(crate) fn from_str(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

pub fn render(
    ui: &mut egui::Ui,
    state: &mut SettingsState,
    layout: &mut LayoutState,
    workspaces: &[Workspace],
    selected_workspace_id: &mut String,
) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            page_heading(ui, "Settings");
            ui.label("Placeholders only; no real secrets are stored or used.");
            ui.add_space(6.0);

            egui::Grid::new("settings_grid")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    ui.label("Selected workspace");
                    egui::ComboBox::from_id_salt("settings_workspace_select")
                        .selected_text(workspace_label(workspaces, selected_workspace_id))
                        .show_ui(ui, |ui| {
                            for workspace in workspaces {
                                ui.selectable_value(
                                    selected_workspace_id,
                                    workspace.id.clone(),
                                    workspace.name.as_str(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("Base currency");
                    ui.text_edit_singleline(&mut state.base_currency);
                    ui.end_row();

                    ui.label("API base URL");
                    ui.text_edit_singleline(&mut state.api_config.base_url);
                    ui.end_row();

                    ui.label("Auth mode");
                    egui::ComboBox::from_id_salt("settings_auth_mode_select")
                        .selected_text(state.api_config.auth_mode.as_str())
                        .show_ui(ui, |ui| {
                            for auth_mode in AuthMode::ALL {
                                ui.selectable_value(
                                    &mut state.api_config.auth_mode,
                                    auth_mode,
                                    auth_mode.as_str(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("Workspace ID/header value");
                    ui.text_edit_singleline(&mut state.api_config.workspace_header_value);
                    ui.end_row();

                    ui.label("Refresh interval (minutes)");
                    ui.add(
                        egui::DragValue::new(&mut state.refresh_interval_minutes).range(1..=1440),
                    );
                    ui.end_row();

                    ui.label("Theme preference");
                    egui::ComboBox::from_id_salt("settings_theme_select")
                        .selected_text(state.theme.as_str())
                        .show_ui(ui, |ui| {
                            for theme in ThemePreference::ALL {
                                ui.selectable_value(&mut state.theme, theme, theme.as_str());
                            }
                        });
                    ui.end_row();

                    ui.label("Density preference");
                    egui::ComboBox::from_id_salt("settings_density_select")
                        .selected_text(state.density.as_str())
                        .show_ui(ui, |ui| {
                            for density in DensityPreference::ALL {
                                ui.selectable_value(&mut state.density, density, density.as_str());
                            }
                        });
                    ui.end_row();

                    ui.label("Show left navigation");
                    ui.checkbox(&mut layout.show_left_navigation, "");
                    ui.end_row();

                    ui.label("Show inspector");
                    ui.checkbox(&mut layout.show_inspector, "");
                    ui.end_row();

                    ui.label("Show context strip");
                    ui.checkbox(&mut layout.show_context_strip, "");
                    ui.end_row();

                    ui.label("Show status bar");
                    ui.checkbox(&mut layout.show_status_bar, "");
                    ui.end_row();
                });

            ui.add_space(8.0);
            ui.label(egui::RichText::new("Data status legend").strong());
            egui::Grid::new("settings_status_legend")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    for (tag, meaning) in [
                        ("FRESH", "current enough for display"),
                        ("STALE", "needs refresh"),
                        ("PENDING", "resolver/backfill pending"),
                        ("FAILED", "source or job failed"),
                        ("MOCK", "local mock data"),
                        ("SEED", "seed dataset"),
                        ("EST", "estimated/computed"),
                        ("MANUAL", "manual override"),
                        ("CONFLICT", "sources disagree"),
                        ("AMBIG", "ambiguous identifier"),
                        ("MISSING", "expected field missing"),
                    ] {
                        ui.monospace(tag);
                        ui.label(meaning);
                        ui.end_row();
                    }
                });
        });
}

fn workspace_label(workspaces: &[Workspace], selected_workspace_id: &str) -> String {
    workspaces
        .iter()
        .find(|workspace| workspace.id == selected_workspace_id)
        .map(|workspace| workspace.name.clone())
        .unwrap_or_else(|| "No workspace".to_owned())
}
