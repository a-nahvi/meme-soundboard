use eframe::egui;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Wake {
    window: Arc<Mutex<Option<egui::Context>>>,
    #[cfg(target_os = "linux")]
    owner: std::thread::Thread,
}

impl Wake {
    pub fn new() -> Self {
        Self {
            window: Arc::new(Mutex::new(None)),
            #[cfg(target_os = "linux")]
            owner: std::thread::current(),
        }
    }

    pub fn set_window(&self, context: Option<&egui::Context>) {
        *self.window.lock().unwrap() = context.cloned();
    }

    pub fn request(&self) {
        #[cfg(target_os = "linux")]
        self.owner.unpark();
        let context = self.window.lock().unwrap().clone();
        if let Some(context) = context {
            context.request_repaint();
        }
    }

    #[cfg(target_os = "linux")]
    pub fn focused(&self) -> bool {
        let context = self.window.lock().unwrap().clone();
        context.is_some_and(|context| context.input(|input| input.focused))
    }
}
