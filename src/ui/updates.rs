use super::{design, icons::Icon, settings::switch_row};
use crate::{
    releases::{self, AvailableUpdate},
    storage::Store,
};
use anyhow::Result;
use eframe::egui::{self, RichText, Ui};
use semver::Version;
use shadcn_egui::components::button::ButtonVariant;
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
pub(super) struct Updates {
    status: Status,
    pending: Option<mpsc::Receiver<Result<Status>>>,
    last_check: Option<Instant>,
    automatic_check: bool,
    notified: Option<Version>,
}

#[derive(Default)]
enum Status {
    #[default]
    Idle,
    Checking,
    Current,
    Available(AvailableUpdate),
    Downloading,
    Installed,
    Error(String),
}

impl Updates {
    pub fn poll(&mut self, ctx: &egui::Context, store: &Store, automatic: bool) -> Option<Version> {
        let notification = self.receive(store);
        if automatic && self.pending.is_none() {
            let now = Instant::now();
            let delay = check_delay(self.last_check, now);
            if delay.is_zero() {
                self.check(ctx, true, now);
            } else {
                ctx.request_repaint_after(delay);
            }
        }
        notification
    }

    pub fn ui(&mut self, ui: &mut Ui, store: &Store, automatic: &mut bool) -> bool {
        let language = design::language(ui);
        let version = releases::INSTALLED_VERSION;
        let mut changed = false;
        design::settings_card(ui, |ui| {
            design::section_heading(
                ui,
                language.text("Updates", "به‌روزرسانی"),
                &language.text(
                    format!("Installed version {version}"),
                    format!("نسخهٔ نصب‌شده {version}"),
                ),
            );
            changed = switch_row(
                ui,
                language.text("Check for updates automatically", "بررسی خودکار به‌روزرسانی"),
                automatic,
            );
            if changed && *automatic {
                self.last_check = None;
                ui.ctx().request_repaint();
            }
            let repository = releases::REPOSITORY;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.pending.is_none(),
                        design::toolbar_button(
                            language.text("Check for updates", "بررسی به‌روزرسانی"),
                            Icon::REFRESH,
                            ButtonVariant::Outline,
                        ),
                    )
                    .clicked()
                {
                    self.check(ui.ctx(), false, Instant::now());
                }
                if ui
                    .add(design::toolbar_button(
                        language.text("Open GitHub releases", "مشاهدهٔ نسخه‌ها در GitHub"),
                        Icon::EXTERNAL_LINK,
                        ButtonVariant::Ghost,
                    ))
                    .clicked()
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                        "https://github.com/{repository}/releases"
                    )));
                }
            });
            match &self.status {
                Status::Idle => {}
                Status::Checking => {
                    design::muted(
                        ui,
                        language.text("Checking GitHub…", "در حال بررسی GitHub…"),
                    );
                }
                Status::Current => {
                    design::muted(
                        ui,
                        language.text("You're up to date.", "آخرین نسخه نصب است."),
                    );
                }
                Status::Available(update) => {
                    let update = update.clone();
                    let version = &update.version;
                    ui.label(
                        RichText::new(language.text(
                            format!("Version {version} is available"),
                            format!("نسخهٔ {version} در دسترس است"),
                        ))
                        .strong(),
                    );
                    if ui
                        .add(design::toolbar_button(
                            language.text("Download and install", "دانلود و نصب"),
                            Icon::DOWNLOAD,
                            ButtonVariant::Default,
                        ))
                        .clicked()
                    {
                        let data = store.root.clone();
                        self.start(ui.ctx(), Status::Downloading, move || {
                            releases::download_and_install(repository, &update, &data)?;
                            Ok(Status::Installed)
                        });
                    }
                }
                Status::Downloading => {
                    design::muted(
                        ui,
                        language.text(
                            "Downloading and verifying the update…",
                            "در حال دانلود و بررسی به‌روزرسانی…",
                        ),
                    );
                }
                Status::Installed => {
                    #[cfg(windows)]
                    let message = language.text(
                        "Installer opened. Follow Setup to apply the update.",
                        "نصب‌کننده باز شد. مراحل نصب را برای به‌روزرسانی ادامه دهید.",
                    );
                    #[cfg(target_os = "linux")]
                    let message = language.text(
                        "Update installed. Quit and reopen Meme Soundboard to use the new version.",
                        "به‌روزرسانی نصب شد. برای استفاده از نسخهٔ جدید، برنامه را کامل ببندید و دوباره باز کنید.",
                    );
                    design::muted(ui, message);
                }
                Status::Error(error) => {
                    let message = language.text(
                        error.as_str(),
                        "به‌روزرسانی انجام نشد. دوباره تلاش کنید یا گزارش عیب‌یابی را ببینید.",
                    );
                    ui.label(RichText::new(message).color(design::palette(ui).destructive));
                }
            }
        });
        changed
    }

    fn check(&mut self, ctx: &egui::Context, automatic: bool, now: Instant) {
        self.last_check = Some(now);
        self.automatic_check = automatic;
        self.start(ctx, Status::Checking, || {
            Ok(match releases::check(releases::REPOSITORY)? {
                Some(update) => Status::Available(update),
                None => Status::Current,
            })
        });
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        status: Status,
        work: impl FnOnce() -> Result<Status> + Send + 'static,
    ) {
        let (send, receive) = mpsc::channel();
        self.status = status;
        self.pending = Some(receive);
        let wake = ctx.clone();
        thread::spawn(move || {
            let _ = send.send(work());
            wake.request_repaint();
        });
    }

    fn receive(&mut self, store: &Store) -> Option<Version> {
        let pending = self.pending.as_ref()?;
        self.status = match pending.try_recv() {
            Ok(Ok(status)) => status,
            Ok(Err(error)) => Status::Error(error.to_string()),
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Status::Error("The update stopped. Check again to retry.".into())
            }
        };
        if let Status::Error(error) = &self.status {
            store.log(error);
        }
        self.pending = None;
        if std::mem::take(&mut self.automatic_check)
            && let Status::Available(update) = &self.status
            && self.notified.as_ref() != Some(&update.version)
        {
            self.notified = Some(update.version.clone());
            return self.notified.clone();
        }
        None
    }
}

fn check_delay(last_check: Option<Instant>, now: Instant) -> Duration {
    last_check.map_or(Duration::ZERO, |last| {
        CHECK_INTERVAL.saturating_sub(now.saturating_duration_since(last))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_at_startup_and_once_per_day() {
        let startup = Instant::now();
        assert_eq!(check_delay(None, startup), Duration::ZERO);
        assert_eq!(check_delay(Some(startup), startup), CHECK_INTERVAL);
        assert_eq!(
            check_delay(Some(startup), startup + CHECK_INTERVAL),
            Duration::ZERO
        );
    }
}
