use super::*;

#[derive(Default)]
pub struct State {
    pub previous_report: Option<PathBuf>,
}

impl Studio {
    pub(super) fn crash_report_notice(&mut self, ctx: &egui::Context) {
        let Some(report) = self.crash_reports.previous_report.clone() else {
            return;
        };
        let mut open = true;
        egui::Window::new("Previous shutdown diagnostic")
            .id(egui::Id::new("crash-report-notice"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("AetherFlow did not finish its previous shutdown. This alone does not establish a crash; an interrupted launch, force quit or system restart may also leave this marker. A local diagnostic report is ready to review.");
                ui.label("Reports are not sent automatically. Review the text before sharing it.");
                ui.horizontal(|ui| {
                    if ui.button("Show report folder").clicked() {
                        self.open_crash_reports();
                        self.crash_reports.previous_report = None;
                    }
                    #[cfg(target_os = "macos")]
                    if ui.button("Import Native Report…").clicked() {
                        if let Some(selected) = rfd::FileDialog::new()
                            .add_filter("macOS crash report", &["ips"])
                            .pick_file()
                        {
                            self.status = match aetherflow_headless::crash_report::import_macos_native_report(
                                &report,
                                &selected,
                            ) {
                                Ok(()) => "Matched session metadata. A sanitized summary was saved locally.".into(),
                                Err(error) => error.to_string(),
                            };
                        }
                    }
                    if ui.button("Copy report path").clicked() {
                        ctx.copy_text(report.display().to_string());
                    }
                    if ui.button("Dismiss").clicked() {
                        self.crash_reports.previous_report = None;
                    }
                });
            });
        if !open {
            self.crash_reports.previous_report = None;
        }
    }

    pub(super) fn open_crash_reports(&mut self) {
        let Some(directory) = aetherflow_headless::crash_report::directory() else {
            self.status = "Crash report folder is unavailable".into();
            return;
        };
        if let Err(error) = std::fs::create_dir_all(&directory) {
            self.status = format!("Could not open crash report folder: {error}");
            return;
        }
        #[cfg(target_os = "macos")]
        let command = std::process::Command::new("/usr/bin/open")
            .arg(&directory)
            .spawn();
        #[cfg(target_os = "windows")]
        let command = std::process::Command::new("explorer")
            .arg(&directory)
            .spawn();
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let command = std::process::Command::new("xdg-open")
            .arg(&directory)
            .spawn();
        self.status = match command {
            Ok(_) => format!("Crash reports: {}", directory.display()),
            Err(error) => format!("Could not open crash report folder: {error}"),
        };
    }
}
