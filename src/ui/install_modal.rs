use crate::core::installer::{execute_install_plan, DistroFamily};
use crate::ui::app::GrubThemeApp;
use crate::ui::i18n::tr;
use eframe::egui::{self, Color32, RichText};

pub fn show_install_modal(app: &mut GrubThemeApp, ctx: &egui::Context) {
    let mut open = app.install_modal.is_some();
    if !open {
        return;
    }

    let s = tr(app.language);
    let mut trigger_execute = false;
    let mut close_clicked = false;

    egui::Window::new(s.install_modal_title)
        .id(egui::Id::new("install_dry_run_modal"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(680.0)
        .default_height(520.0)
        .show(ctx, |ui| {
            let Some(modal) = app.install_modal.as_ref() else {
                return;
            };
            let plan = &modal.plan;

            ui.label(
                RichText::new(format!(
                    "{} {} ({})",
                    s.distro_label, plan.distro.pretty_name, plan.distro.family
                ))
                .strong(),
            );
            ui.label(format!("{} {}", s.target_theme_dir, plan.target_theme_dir.display()));
            ui.label(format!("{} {}", s.backup_grub_path, plan.backup_path.display()));

            if !plan.warnings.is_empty() {
                ui.add_space(4.0);
                for w in &plan.warnings {
                    ui.colored_label(
                        Color32::from_rgb(250, 204, 21),
                        format!("{} {w}", s.warning_prefix),
                    );
                }
            }

            ui.add_space(8.0);
            ui.label(RichText::new(s.commands_to_run).strong());
            egui::Frame::dark_canvas(ui.style())
                .inner_margin(8.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("commands_scroll")
                        .max_height(120.0)
                        .show(ui, |ui| {
                            for cmd in &plan.commands {
                                ui.monospace(cmd);
                            }
                        });
                });

            ui.add_space(8.0);
            ui.label(RichText::new(s.grub_diff_label).strong());
            egui::Frame::dark_canvas(ui.style())
                .inner_margin(8.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("diff_scroll")
                        .max_height(180.0)
                        .show(ui, |ui| {
                            for line in plan.grub_diff.lines() {
                                let color = if line.starts_with("+ ") {
                                    Color32::from_rgb(74, 222, 128)
                                } else if line.starts_with("- ") {
                                    Color32::from_rgb(248, 113, 113)
                                } else {
                                    Color32::LIGHT_GRAY
                                };
                                ui.label(RichText::new(line).monospace().color(color));
                            }
                        });
                });

            if let Some(res) = &modal.execution_output {
                ui.add_space(8.0);
                match res {
                    Ok(out) => {
                        ui.colored_label(Color32::from_rgb(74, 222, 128), s.install_success);
                        if !out.is_empty() {
                            egui::ScrollArea::vertical()
                                .id_salt("exec_out_scroll")
                                .max_height(80.0)
                                .show(ui, |ui| {
                                    ui.monospace(out);
                                });
                        }
                    }
                    Err(err) => {
                        ui.colored_label(
                            Color32::from_rgb(248, 113, 113),
                            format!("{} {err}", s.install_error_prefix),
                        );
                    }
                }
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let can_run = plan.distro.family != DistroFamily::Unknown;
                if ui
                    .add_enabled(can_run, egui::Button::new(s.confirm_install_btn))
                    .clicked()
                {
                    trigger_execute = true;
                }
                if ui.button(s.close).clicked() {
                    close_clicked = true;
                }
            });
        });

    if trigger_execute {
        let plan_clone = app.install_modal.as_ref().map(|m| m.plan.clone());
        if let Some(plan) = plan_clone {
            let result = execute_install_plan(&app.config, &plan).map_err(|e| e.to_string());
            if let Some(modal) = app.install_modal.as_mut() {
                modal.execution_output = Some(result);
            }
        }
    }

    if !open || close_clicked {
        app.install_modal = None;
    }
}
