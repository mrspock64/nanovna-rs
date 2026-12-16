//! The "Check for updates" line at the bottom of Home. Runs only when the user presses the
//! button, and only reads GitHub's public release list (see `nanovna::update`).
use super::i18n::{t, tf};
use eframe::egui::{self, Color32, RichText};
use nanovna::update::{self, Release};
use std::sync::mpsc::{channel, Receiver};

#[derive(Default)]
pub enum State {
    #[default]
    Idle,
    Checking(Receiver<Result<Release, String>>),
    Newer(Release),
    UpToDate,
    Failed(String),
}

impl State {
    fn start(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(update::fetch_latest().map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
        *self = State::Checking(rx);
    }

    fn poll(&mut self) {
        if let State::Checking(rx) = self {
            if let Ok(r) = rx.try_recv() {
                *self = match r {
                    Ok(rel) if update::is_newer(update::current(), &rel.version) => State::Newer(rel),
                    Ok(_) => State::UpToDate,
                    Err(e) => State::Failed(e),
                };
            }
        }
    }
}

pub fn show(state: &mut State, ui: &mut egui::Ui) {
    state.poll();
    let ctx = ui.ctx().clone();
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tf("Version {}", vec![update::current().to_string()])).weak());
        match state {
            State::Checking(_) => {
                ui.spinner();
                ui.label(RichText::new(t("Checking GitHub…")).weak());
            }
            _ => {
                if ui.small_button(t("Check for updates")).on_hover_text(t("Asks GitHub whether a newer version has been published. Nothing is downloaded or installed.")).clicked() {
                    state.start(&ctx);
                }
            }
        }
        match state {
            State::Newer(r) => {
                ui.label(RichText::new(tf("Version {} is available.", vec![r.version.clone()])).color(Color32::from_rgb(120, 220, 120)));
                ui.hyperlink_to(t("Open the download page"), r.url.clone());
            }
            State::UpToDate => {
                ui.label(RichText::new(t("✔ You have the latest version.")).weak());
            }
            State::Failed(e) => {
                ui.label(RichText::new(tf("Could not check: {}", vec![e.clone()])).color(Color32::from_rgb(240, 190, 80)));
            }
            _ => {}
        }
    });
}
