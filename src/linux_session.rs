use crate::{storage::Store, ui::App, update, wake::Wake};
use anyhow::Result;
use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::RefCell, os::unix::fs::FileTypeExt, path::PathBuf, rc::Rc};

// Wayland needs to destroy a toplevel to remove it from the taskbar. The audio,
// portal session, and library belong to the process and outlive each window.
pub fn run(store: Store, background: bool, options: eframe::NativeOptions) -> Result<()> {
    let app = Rc::new(RefCell::new(None));
    let wake = Wake::new();
    update::listen_for_requests(wake.clone(), &store.root);

    if background && wayland_available() {
        *app.borrow_mut() = Some(App::new(
            &egui::Context::default(),
            store.clone(),
            true,
            true,
            wake.clone(),
        )?);
    }

    loop {
        if let Some(app) = app.borrow_mut().as_mut()
            && app.wayland_detached()
            && !app.wait_for_window()
        {
            return Ok(());
        }

        let state = app.clone();
        let store = store.clone();
        let window_wake = wake.clone();
        eframe::run_native(
            crate::APP_NAME,
            options.clone(),
            Box::new(move |context| {
                let mut app = state.borrow_mut();
                let ctx = &context.egui_ctx;
                window_wake.set_window(Some(ctx));
                if let Some(app) = app.as_mut() {
                    app.attach_window(ctx);
                } else {
                    let wayland = matches!(
                        context.window_handle().map(|handle| handle.as_raw()),
                        Ok(RawWindowHandle::Wayland(_))
                    );
                    *app = Some(App::new(ctx, store, background, wayland, window_wake)?);
                }
                drop(app);
                Ok(Box::new(Window { state }))
            }),
        )
        .map_err(|error| anyhow::anyhow!("{error}"))?;

        wake.set_window(None);
        if !app.borrow().as_ref().is_some_and(App::wayland_detached) {
            return Ok(());
        }
    }
}

fn wayland_available() -> bool {
    if std::env::var_os("WAYLAND_SOCKET").is_some() {
        return true;
    }
    let Some(display) = std::env::var_os("WAYLAND_DISPLAY") else {
        return false;
    };
    let path = PathBuf::from(display);
    let socket = if path.is_absolute() {
        path
    } else if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        PathBuf::from(runtime).join(path)
    } else {
        return false;
    };
    socket
        .metadata()
        .is_ok_and(|info| info.file_type().is_socket())
}

struct Window {
    state: Rc<RefCell<Option<App>>>,
}

impl eframe::App for Window {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(app) = self.state.borrow_mut().as_mut() {
            app.logic(ctx, frame);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(app) = self.state.borrow_mut().as_mut() {
            app.ui(ui, frame);
        }
    }
}
