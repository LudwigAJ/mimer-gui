use crate::domain::{JobRun, JobStatus, ScheduledJob};
use crate::filter::any_contains_ci;
use crate::pages::{bool_text, format_number, format_source, header_cell, page_heading};
use crate::table_state::{TableId, TableState};
use eframe::egui::{self, Color32};
use egui_extras::{Column, TableBuilder};

#[derive(Clone, Debug)]
pub struct JobsState {
    pub filter: String,
    pub scheduled_table: TableState,
    pub runs_table: TableState,
    pub active_table: TableId,
}

impl Default for JobsState {
    fn default() -> Self {
        Self {
            filter: String::new(),
            scheduled_table: TableState::new(TableId::ScheduledJobs),
            runs_table: TableState::new(TableId::JobRuns),
            active_table: TableId::ScheduledJobs,
        }
    }
}

pub fn render(
    ui: &mut egui::Ui,
    scheduled_jobs: &[ScheduledJob],
    job_runs: &[JobRun],
    mock_job_message: &mut Option<String>,
    state: &mut JobsState,
) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            page_heading(ui, "Jobs");
            ui.horizontal(|ui| {
                if ui.button("Run now").clicked() {
                    *mock_job_message = Some(
                        "Mock run queued: manual refresh request captured locally.".to_owned(),
                    );
                }
                if let Some(message) = mock_job_message.as_deref() {
                    ui.label(message);
                }
            });
            ui.add_space(6.0);
            filters(ui, state);
            ui.add_space(4.0);
            scheduled_jobs_table(ui, scheduled_jobs, state);
            ui.add_space(8.0);
            job_runs_table(ui, job_runs, state);
        });
}

pub fn handle_keyboard(
    ctx: &egui::Context,
    scheduled_jobs: &[ScheduledJob],
    job_runs: &[JobRun],
    mock_job_message: &mut Option<String>,
    state: &mut JobsState,
) -> bool {
    if ctx.text_edit_focused() {
        return false;
    }

    match state.active_table {
        TableId::JobRuns => handle_job_run_keyboard(ctx, job_runs, mock_job_message, state),
        _ => handle_scheduled_job_keyboard(ctx, scheduled_jobs, mock_job_message, state),
    }
}

fn handle_scheduled_job_keyboard(
    ctx: &egui::Context,
    scheduled_jobs: &[ScheduledJob],
    mock_job_message: &mut Option<String>,
    state: &mut JobsState,
) -> bool {
    let visible_indices = visible_scheduled_job_indices(scheduled_jobs, &state.filter);
    let mut moved = false;
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
        state
            .scheduled_table
            .selection
            .move_by(&visible_indices, -1);
        moved = true;
    }
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
        state.scheduled_table.selection.move_by(&visible_indices, 1);
        moved = true;
    }
    if moved {
        state.runs_table.clear_selection();
        state.active_table = TableId::ScheduledJobs;
    }

    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        if state.scheduled_table.selected_index().is_none() {
            state.scheduled_table.selection.move_by(&visible_indices, 1);
        }
        if let Some(job) = state
            .scheduled_table
            .selected_index()
            .and_then(|index| scheduled_jobs.get(index))
        {
            *mock_job_message = Some(format!(
                "DETAIL scheduled job {} | {} | next {}",
                job.name, job.job_type, job.next_run
            ));
            return true;
        }
    }

    false
}

fn handle_job_run_keyboard(
    ctx: &egui::Context,
    job_runs: &[JobRun],
    mock_job_message: &mut Option<String>,
    state: &mut JobsState,
) -> bool {
    let visible_indices = visible_job_run_indices(job_runs, &state.filter);
    let mut moved = false;
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
        state.runs_table.selection.move_by(&visible_indices, -1);
        moved = true;
    }
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
        state.runs_table.selection.move_by(&visible_indices, 1);
        moved = true;
    }
    if moved {
        state.scheduled_table.clear_selection();
        state.active_table = TableId::JobRuns;
    }

    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        if state.runs_table.selected_index().is_none() {
            state.runs_table.selection.move_by(&visible_indices, 1);
        }
        if let Some(run) = state
            .runs_table
            .selected_index()
            .and_then(|index| job_runs.get(index))
        {
            *mock_job_message = Some(format!(
                "DETAIL run {} | {} | {}",
                run.id,
                run.job_type,
                run.status.as_str()
            ));
            return true;
        }
    }

    false
}

fn filters(ui: &mut egui::Ui, state: &mut JobsState) {
    ui.horizontal(|ui| {
        ui.label("Filter");
        ui.add_sized(
            [270.0, 20.0],
            egui::TextEdit::singleline(&mut state.filter)
                .hint_text("name / type / source / status"),
        );
        if ui.button("Clear").clicked() {
            state.filter.clear();
            state.scheduled_table.clear_selection();
            state.runs_table.clear_selection();
        }
    });
}

fn scheduled_jobs_table(ui: &mut egui::Ui, scheduled_jobs: &[ScheduledJob], state: &mut JobsState) {
    let filtered_jobs = visible_scheduled_job_indices(scheduled_jobs, &state.filter);
    state
        .scheduled_table
        .selection
        .retain_visible(&filtered_jobs);
    ui.label(
        egui::RichText::new(format!(
            "Scheduled jobs ({}/{})",
            filtered_jobs.len(),
            scheduled_jobs.len()
        ))
        .strong(),
    );
    TableBuilder::new(ui)
        .id_salt("scheduled_jobs_table")
        .striped(true)
        .resizable(true)
        .max_scroll_height(210.0)
        .column(Column::initial(210.0).at_least(150.0).clip(true))
        .column(Column::initial(92.0).at_least(72.0))
        .column(Column::initial(150.0).at_least(110.0).clip(true))
        .column(Column::initial(120.0).at_least(96.0))
        .column(Column::initial(68.0).at_least(56.0))
        .column(Column::initial(128.0).at_least(108.0))
        .column(Column::remainder().at_least(128.0))
        .header(18.0, |mut header| {
            for label in [
                "Name", "Type", "Source", "Cron", "Active", "Last run", "Next run",
            ] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for index in filtered_jobs {
                let job = &scheduled_jobs[index];
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        if ui
                            .selectable_label(
                                state.scheduled_table.selection.is_selected(index)
                                    && state.runs_table.selected_index().is_none(),
                                &job.name,
                            )
                            .clicked()
                        {
                            state.scheduled_table.select(index);
                            state.runs_table.clear_selection();
                            state.active_table = TableId::ScheduledJobs;
                        }
                    });
                    row.col(|ui| {
                        ui.label(&job.job_type);
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&job.source));
                    });
                    row.col(|ui| {
                        ui.monospace(&job.cron_schedule);
                    });
                    row.col(|ui| {
                        ui.label(bool_text(job.active));
                    });
                    row.col(|ui| {
                        ui.label(&job.last_run);
                    });
                    row.col(|ui| {
                        ui.label(&job.next_run);
                    });
                });
            }
        });
}

fn job_runs_table(ui: &mut egui::Ui, job_runs: &[JobRun], state: &mut JobsState) {
    let filtered_runs = visible_job_run_indices(job_runs, &state.filter);
    state.runs_table.selection.retain_visible(&filtered_runs);
    ui.label(
        egui::RichText::new(format!(
            "Recent job runs ({}/{})",
            filtered_runs.len(),
            job_runs.len()
        ))
        .strong(),
    );
    TableBuilder::new(ui)
        .id_salt("job_runs_table")
        .striped(true)
        .resizable(true)
        .max_scroll_height(300.0)
        .column(Column::initial(96.0).at_least(76.0))
        .column(Column::initial(150.0).at_least(110.0).clip(true))
        .column(Column::initial(92.0).at_least(72.0))
        .column(Column::initial(128.0).at_least(104.0))
        .column(Column::initial(128.0).at_least(104.0))
        .column(Column::initial(78.0).at_least(60.0))
        .column(Column::initial(78.0).at_least(60.0))
        .column(Column::initial(70.0).at_least(56.0))
        .column(Column::remainder().at_least(180.0).clip(true))
        .header(18.0, |mut header| {
            for label in [
                "Type", "Source", "Status", "Started", "Finished", "Inserted", "Updated", "Failed",
                "Message",
            ] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for index in filtered_runs {
                let run = &job_runs[index];
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        if ui
                            .selectable_label(
                                state.runs_table.selection.is_selected(index),
                                &run.job_type,
                            )
                            .clicked()
                        {
                            state.runs_table.select(index);
                            state.scheduled_table.clear_selection();
                            state.active_table = TableId::JobRuns;
                        }
                    });
                    row.col(|ui| {
                        ui.monospace(format_source(&run.source));
                    });
                    row.col(|ui| {
                        ui.colored_label(status_color(run.status), run.status.as_str());
                    });
                    row.col(|ui| {
                        ui.label(&run.started);
                    });
                    row.col(|ui| {
                        ui.label(run.finished.as_deref().unwrap_or("-"));
                    });
                    row.col(|ui| {
                        ui.label(format_number(f64::from(run.inserted), 0));
                    });
                    row.col(|ui| {
                        ui.label(format_number(f64::from(run.updated), 0));
                    });
                    row.col(|ui| {
                        ui.label(format_number(f64::from(run.failed), 0));
                    });
                    row.col(|ui| {
                        ui.label(&run.message);
                    });
                });
            }
        });
}

fn visible_scheduled_job_indices(scheduled_jobs: &[ScheduledJob], filter: &str) -> Vec<usize> {
    scheduled_jobs
        .iter()
        .enumerate()
        .filter(|(_, job)| scheduled_job_matches(job, filter))
        .map(|(index, _)| index)
        .collect()
}

fn visible_job_run_indices(job_runs: &[JobRun], filter: &str) -> Vec<usize> {
    job_runs
        .iter()
        .enumerate()
        .filter(|(_, run)| job_run_matches(run, filter))
        .map(|(index, _)| index)
        .collect()
}

fn scheduled_job_matches(job: &ScheduledJob, filter: &str) -> bool {
    any_contains_ci(
        [
            job.name.as_str(),
            job.job_type.as_str(),
            job.source.as_str(),
            job.cron_schedule.as_str(),
            job.last_run.as_str(),
            job.next_run.as_str(),
            if job.active { "active" } else { "inactive" },
        ],
        filter,
    )
}

fn job_run_matches(run: &JobRun, filter: &str) -> bool {
    any_contains_ci(
        [
            run.id.as_str(),
            run.job_type.as_str(),
            run.source.as_str(),
            run.status.as_str(),
            run.started.as_str(),
            run.finished.as_deref().unwrap_or("-"),
            run.message.as_str(),
        ],
        filter,
    )
}

fn status_color(status: JobStatus) -> Color32 {
    match status {
        JobStatus::Queued => Color32::from_rgb(150, 170, 210),
        JobStatus::Running => Color32::from_rgb(100, 170, 220),
        JobStatus::Succeeded => Color32::from_rgb(120, 190, 120),
        JobStatus::Failed => Color32::from_rgb(230, 110, 95),
    }
}
