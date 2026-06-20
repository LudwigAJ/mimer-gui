use crate::domain::{ExposureBreakdown, ExposureSlice};
use crate::pages::{format_pct, header_cell, page_heading};
use eframe::egui;
use egui_extras::{Column, TableBuilder};

pub fn render(ui: &mut egui::Ui, exposure: &ExposureBreakdown) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            page_heading(ui, "Exposure");
            breakdown_table(
                ui,
                "country_exposure_table",
                "Country exposure",
                &exposure.countries,
            );
            ui.add_space(8.0);
            breakdown_table(
                ui,
                "sector_exposure_table",
                "Sector exposure",
                &exposure.sectors,
            );
            ui.add_space(8.0);
            breakdown_table(
                ui,
                "currency_exposure_table",
                "Currency exposure",
                &exposure.currencies,
            );
            ui.add_space(8.0);
            breakdown_table(
                ui,
                "top_underlying_holdings_table",
                "Top underlying holdings",
                &exposure.top_holdings,
            );
            ui.add_space(8.0);
            diagnostics_table(ui);
        });
}

fn breakdown_table(ui: &mut egui::Ui, id: &str, title: &str, rows: &[ExposureSlice]) {
    ui.label(egui::RichText::new(title).strong());
    TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .resizable(true)
        .max_scroll_height(170.0)
        .column(Column::initial(240.0).at_least(160.0).clip(true))
        .column(Column::remainder().at_least(90.0))
        .header(18.0, |mut header| {
            header.col(|ui| header_cell(ui, "Bucket"));
            header.col(|ui| header_cell(ui, "Weight"));
        })
        .body(|mut body| {
            for item in rows {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        ui.label(&item.label);
                    });
                    row.col(|ui| {
                        ui.label(format_pct(item.value_pct));
                    });
                });
            }
        });
}

fn diagnostics_table(ui: &mut egui::Ui) {
    ui.label(egui::RichText::new("Source/staleness diagnostics").strong());
    TableBuilder::new(ui)
        .id_salt("exposure_diagnostics_table")
        .striped(true)
        .resizable(true)
        .max_scroll_height(120.0)
        .column(Column::initial(160.0).at_least(120.0))
        .column(Column::initial(120.0).at_least(90.0))
        .column(Column::initial(100.0).at_least(78.0))
        .column(Column::remainder().at_least(180.0).clip(true))
        .header(18.0, |mut header| {
            for label in ["Input", "Source", "Status", "Note"] {
                header.col(|ui| header_cell(ui, label));
            }
        })
        .body(|mut body| {
            for (input, source, status, note) in [
                (
                    "Holdings",
                    "SRC: issuer",
                    "SEED",
                    "factsheet look-through snapshot",
                ),
                (
                    "Prices",
                    "SRC: stooq",
                    "STALE",
                    "VHYL close older than threshold",
                ),
                ("FX", "SRC: mock", "FRESH", "mock GBP conversion basis"),
            ] {
                body.row(20.0, |mut row| {
                    row.col(|ui| {
                        ui.label(input);
                    });
                    row.col(|ui| {
                        ui.monospace(source);
                    });
                    row.col(|ui| {
                        ui.label(status);
                    });
                    row.col(|ui| {
                        ui.label(note);
                    });
                });
            }
        });
}
