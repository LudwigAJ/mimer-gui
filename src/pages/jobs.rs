use crate::domain::{JobRun, JobStatus, ScheduledJob};
use crate::filter::any_contains_ci;
use crate::pages::{
    bool_text, format_number, format_source, header_cell, page_heading, sortable_header_cell,
};
use crate::table_state::{SortSpec, TableId, TableState};
use eframe::egui::{self, Color32};
use egui_extras::{Column, TableBuilder};
use std::cmp::Ordering;

const COL_NAME: &str = "name";
const COL_TYPE: &str = "type";
const COL_SOURCE: &str = "source";
const COL_ACTIVE: &str = "active";
const COL_LAST_RUN: &str = "last_run";
const COL_NEXT_RUN: &str = "next_run";
const COL_STATUS: &str = "status";
const COL_STARTED: &str = "started";
const COL_FINISHED: &str = "finished";
const COL_INSERTED: &str = "inserted";
const COL_UPDATED: &str = "updated";
const COL_FAILED: &str = "failed";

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
            scheduled_jobs_table(ui, scheduled_jobs, mock_job_message, state);
            ui.add_space(8.0);
            job_runs_table(ui, job_runs, mock_job_message, state);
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
    let visible_indices = visible_scheduled_job_indices(scheduled_jobs, state);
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
    let visible_indices = visible_job_run_indices(job_runs, state);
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

fn scheduled_jobs_table(
    ui: &mut egui::Ui,
    scheduled_jobs: &[ScheduledJob],
    mock_job_message: &mut Option<String>,
    state: &mut JobsState,
) {
    let filtered_jobs = visible_scheduled_job_indices(scheduled_jobs, state);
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
            header.col(|ui| sortable_header_cell(ui, &mut state.scheduled_table, COL_NAME, "Name"));
            header.col(|ui| sortable_header_cell(ui, &mut state.scheduled_table, COL_TYPE, "Type"));
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.scheduled_table, COL_SOURCE, "Source")
            });
            header.col(|ui| header_cell(ui, "Cron"));
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.scheduled_table, COL_ACTIVE, "Active")
            });
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.scheduled_table, COL_LAST_RUN, "Last run")
            });
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.scheduled_table, COL_NEXT_RUN, "Next run")
            });
        })
        .body(|mut body| {
            for index in filtered_jobs {
                let job = scheduled_jobs[index].clone();
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        let response = ui.selectable_label(
                            state.scheduled_table.selection.is_selected(index)
                                && state.runs_table.selected_index().is_none(),
                            &job.name,
                        );
                        if response.clicked() {
                            state.scheduled_table.select(index);
                            state.runs_table.clear_selection();
                            state.active_table = TableId::ScheduledJobs;
                        }
                        response.context_menu(|ui| {
                            if ui.button("Run Now").clicked() {
                                *mock_job_message = Some(format!("QUEUED mock job {}", job.name));
                                ui.close();
                            }
                            if ui.button("Show Runs").clicked() {
                                *mock_job_message = Some(format!("DETAIL runs for {}", job.name));
                                ui.close();
                            }
                            if ui.button("Show Log").clicked() {
                                *mock_job_message =
                                    Some(format!("LOG mock scheduled job {}", job.name));
                                ui.close();
                            }
                            if ui.button("Copy Row Label").clicked() {
                                ui.copy_text(job.name.clone());
                                ui.close();
                            }
                        });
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

fn job_runs_table(
    ui: &mut egui::Ui,
    job_runs: &[JobRun],
    mock_job_message: &mut Option<String>,
    state: &mut JobsState,
) {
    let filtered_runs = visible_job_run_indices(job_runs, state);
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
            header.col(|ui| sortable_header_cell(ui, &mut state.runs_table, COL_TYPE, "Type"));
            header.col(|ui| sortable_header_cell(ui, &mut state.runs_table, COL_SOURCE, "Source"));
            header.col(|ui| sortable_header_cell(ui, &mut state.runs_table, COL_STATUS, "Status"));
            header
                .col(|ui| sortable_header_cell(ui, &mut state.runs_table, COL_STARTED, "Started"));
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.runs_table, COL_FINISHED, "Finished")
            });
            header.col(|ui| {
                sortable_header_cell(ui, &mut state.runs_table, COL_INSERTED, "Inserted")
            });
            header
                .col(|ui| sortable_header_cell(ui, &mut state.runs_table, COL_UPDATED, "Updated"));
            header.col(|ui| sortable_header_cell(ui, &mut state.runs_table, COL_FAILED, "Failed"));
            header.col(|ui| header_cell(ui, "Message"));
        })
        .body(|mut body| {
            for index in filtered_runs {
                let run = job_runs[index].clone();
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        let response = ui.selectable_label(
                            state.runs_table.selection.is_selected(index),
                            &run.job_type,
                        );
                        if response.clicked() {
                            state.runs_table.select(index);
                            state.scheduled_table.clear_selection();
                            state.active_table = TableId::JobRuns;
                        }
                        response.context_menu(|ui| {
                            if ui.button("Show Runs").clicked() {
                                *mock_job_message = Some(format!("DETAIL run {}", run.id));
                                ui.close();
                            }
                            if ui.button("Show Log").clicked() {
                                *mock_job_message =
                                    Some(format!("LOG {} | {}", run.id, run.message));
                                ui.close();
                            }
                            if ui.button("Copy Row Label").clicked() {
                                ui.copy_text(run.id.clone());
                                ui.close();
                            }
                        });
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

fn visible_scheduled_job_indices(scheduled_jobs: &[ScheduledJob], state: &JobsState) -> Vec<usize> {
    let mut indices = scheduled_jobs
        .iter()
        .enumerate()
        .filter(|(_, job)| scheduled_job_matches(job, &state.filter))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    sort_scheduled_job_indices(
        scheduled_jobs,
        &mut indices,
        state.scheduled_table.sort.as_ref(),
    );
    indices
}

fn visible_job_run_indices(job_runs: &[JobRun], state: &JobsState) -> Vec<usize> {
    let mut indices = job_runs
        .iter()
        .enumerate()
        .filter(|(_, run)| job_run_matches(run, &state.filter))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    sort_job_run_indices(job_runs, &mut indices, state.runs_table.sort.as_ref());
    indices
}

fn sort_scheduled_job_indices(
    scheduled_jobs: &[ScheduledJob],
    indices: &mut [usize],
    sort: Option<&SortSpec>,
) {
    let Some(sort) = sort else {
        return;
    };

    indices.sort_by(|left, right| {
        sort.direction
            .apply(compare_scheduled_jobs(
                &scheduled_jobs[*left],
                &scheduled_jobs[*right],
                &sort.column,
            ))
            .then_with(|| scheduled_jobs[*left].name.cmp(&scheduled_jobs[*right].name))
    });
}

fn sort_job_run_indices(job_runs: &[JobRun], indices: &mut [usize], sort: Option<&SortSpec>) {
    let Some(sort) = sort else {
        return;
    };

    indices.sort_by(|left, right| {
        sort.direction
            .apply(compare_job_runs(
                &job_runs[*left],
                &job_runs[*right],
                &sort.column,
            ))
            .then_with(|| job_runs[*left].id.cmp(&job_runs[*right].id))
    });
}

fn compare_scheduled_jobs(left: &ScheduledJob, right: &ScheduledJob, column: &str) -> Ordering {
    match column {
        COL_NAME => left.name.cmp(&right.name),
        COL_TYPE => left.job_type.cmp(&right.job_type),
        COL_SOURCE => left.source.cmp(&right.source),
        COL_ACTIVE => left.active.cmp(&right.active),
        COL_LAST_RUN => left.last_run.cmp(&right.last_run),
        COL_NEXT_RUN => left.next_run.cmp(&right.next_run),
        _ => Ordering::Equal,
    }
}

fn compare_job_runs(left: &JobRun, right: &JobRun, column: &str) -> Ordering {
    match column {
        COL_TYPE => left.job_type.cmp(&right.job_type),
        COL_SOURCE => left.source.cmp(&right.source),
        COL_STATUS => job_status_rank(left.status).cmp(&job_status_rank(right.status)),
        COL_STARTED => left.started.cmp(&right.started),
        COL_FINISHED => left.finished.cmp(&right.finished),
        COL_INSERTED => left.inserted.cmp(&right.inserted),
        COL_UPDATED => left.updated.cmp(&right.updated),
        COL_FAILED => left.failed.cmp(&right.failed),
        _ => Ordering::Equal,
    }
}

fn job_status_rank(status: JobStatus) -> u8 {
    match status {
        JobStatus::Queued => 0,
        JobStatus::Running => 1,
        JobStatus::Succeeded => 2,
        JobStatus::Failed => 3,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn scheduled_job(name: &str, next_run: &str) -> ScheduledJob {
        ScheduledJob {
            name: name.to_owned(),
            job_type: "prices".to_owned(),
            source: "mock".to_owned(),
            cron_schedule: "* * * * *".to_owned(),
            active: true,
            last_run: "2026-06-19".to_owned(),
            next_run: next_run.to_owned(),
        }
    }

    fn job_run(id: &str, failed: u32) -> JobRun {
        JobRun {
            id: id.to_owned(),
            job_type: "prices".to_owned(),
            source: "mock".to_owned(),
            status: JobStatus::Succeeded,
            started: "2026-06-20".to_owned(),
            finished: Some("2026-06-20".to_owned()),
            inserted: 0,
            updated: 0,
            failed,
            message: "done".to_owned(),
        }
    }

    #[test]
    fn sorts_scheduled_jobs_by_next_run() {
        let jobs = vec![
            scheduled_job("late", "2026-06-22"),
            scheduled_job("early", "2026-06-21"),
        ];
        let mut state = JobsState::default();
        state.scheduled_table.toggle_sort(COL_NEXT_RUN);

        assert_eq!(visible_scheduled_job_indices(&jobs, &state), vec![1, 0]);
    }

    #[test]
    fn sorts_job_runs_by_failed_desc() {
        let runs = vec![job_run("a", 0), job_run("b", 2)];
        let mut state = JobsState::default();
        state.runs_table.toggle_sort(COL_FAILED);
        state.runs_table.toggle_sort(COL_FAILED);

        assert_eq!(visible_job_run_indices(&runs, &state), vec![1, 0]);
    }
}
