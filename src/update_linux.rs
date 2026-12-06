use anyhow::Result;
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    os::linux::net::SocketAddrExt,
    os::unix::net::{SocketAddr, UnixDatagram},
    path::Path,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    thread,
};

static SHOW_REQUESTED: AtomicBool = AtomicBool::new(false);

fn address(data: &Path) -> io::Result<SocketAddr> {
    let mut hash = DefaultHasher::new();
    fs::canonicalize(data)?.hash(&mut hash);
    SocketAddr::from_abstract_name(format!("meme-soundboard-{:016x}", hash.finish()))
}

pub fn listen_for_requests(context: &eframe::CreationContext<'_>, data: &Path) {
    let Ok(listener) = address(data).and_then(|address| UnixDatagram::bind_addr(&address)) else {
        return;
    };
    let ctx = context.egui_ctx.clone();
    thread::spawn(move || {
        let mut message = [0];
        while let Ok(size) = listener.recv(&mut message) {
            if size == 1 && message[0] == 1 {
                SHOW_REQUESTED.store(true, Relaxed);
                ctx.request_repaint();
            }
        }
    });
}

pub fn show_running_install(_: &Path, data: &Path) -> Result<bool> {
    match UnixDatagram::unbound()?.send_to_addr(&[1], &address(data)?) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::ConnectionRefused => Ok(false),
        Err(err) => Err(err.into()),
    }
}

pub fn show_requested() -> bool {
    SHOW_REQUESTED.swap(false, Relaxed)
}
