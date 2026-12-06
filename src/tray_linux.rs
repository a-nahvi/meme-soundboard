use crate::language::Language;
use anyhow::Result;
use eframe::egui;
use ksni::{
    Icon, MenuItem,
    blocking::{Handle, TrayMethods},
    menu::StandardItem,
};
use std::sync::mpsc::{self, Receiver, Sender};

pub enum Action {
    Show,
    Stop,
    Quit,
}

pub struct Tray {
    icon: Option<Handle<IconMenu>>,
    ctx: egui::Context,
    send: Sender<Action>,
    pub actions: Receiver<Action>,
}

impl Tray {
    pub fn new(ctx: &egui::Context) -> Self {
        let (send, actions) = mpsc::channel();
        Self {
            icon: None,
            ctx: ctx.clone(),
            send,
            actions,
        }
    }

    pub fn enabled(&self) -> bool {
        self.icon.as_ref().is_some_and(|icon| !icon.is_closed())
    }

    pub fn enable(&mut self, enabled: bool, language: Language) -> Result<()> {
        if !enabled {
            if let Some(icon) = self.icon.take() {
                icon.shutdown();
            }
        } else if !self.enabled() {
            self.icon = Some(
                IconMenu {
                    language,
                    ctx: self.ctx.clone(),
                    send: self.send.clone(),
                }
                .spawn()?,
            );
        }
        Ok(())
    }

    pub fn set_language(&self, language: Language) -> Result<()> {
        if let Some(icon) = &self.icon {
            icon.update(|menu| menu.language = language);
        }
        Ok(())
    }
}

struct IconMenu {
    language: Language,
    ctx: egui::Context,
    send: Sender<Action>,
}

impl IconMenu {
    fn send(&self, action: Action) {
        if self.send.send(action).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

impl ksni::Tray for IconMenu {
    fn id(&self) -> String {
        "io.github.a_nahvi.MemeSoundboard".into()
    }

    fn title(&self) -> String {
        "Meme Soundboard".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let logo = crate::window_icon();
        let mut pixels = logo.rgba;
        // StatusNotifierItem expects channel order ARGB.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.rotate_right(1);
        }
        vec![Icon {
            width: logo.width as i32,
            height: logo.height as i32,
            data: pixels,
        }]
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(Action::Show);
    }

    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        self.send(Action::Show);
        false
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let language = self.language;
        vec![
            StandardItem {
                label: language
                    .text("Open Meme Soundboard", "باز کردن Meme Soundboard")
                    .into(),
                activate: Box::new(|menu: &mut Self| menu.send(Action::Show)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: language.text("Stop playback", "توقف پخش").into(),
                activate: Box::new(|menu: &mut Self| menu.send(Action::Stop)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: language.text("Quit", "خروج").into(),
                activate: Box::new(|menu: &mut Self| menu.send(Action::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }
}
