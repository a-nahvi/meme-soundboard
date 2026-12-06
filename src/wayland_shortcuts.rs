use crate::{shortcuts::Event, wake::Wake};
use anyhow::{Context, Result, bail};
use ashpd::desktop::global_shortcuts::{Activated, GlobalShortcuts, NewShortcut, Shortcut};
use futures_lite::{StreamExt, future};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use std::{
    collections::HashMap,
    pin::pin,
    sync::{Arc, Mutex, mpsc::Sender},
    thread,
    time::Duration,
};

pub struct Requested {
    pub id: String,
    pub key: HotKey,
    pub description: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pending,
    Active,
    Unavailable,
}

struct State {
    status: Status,
    bound: HashMap<u32, String>,
}

pub struct Portal {
    requests: async_channel::Sender<Vec<Requested>>,
    state: Arc<Mutex<State>>,
}

impl Portal {
    pub fn start(
        activate: Arc<dyn Fn(u32) + Send + Sync>,
        events: Sender<Event>,
        wake: Wake,
    ) -> Result<Self> {
        let (requests, incoming) = async_channel::unbounded();
        let state = Arc::new(Mutex::new(State {
            status: Status::Active,
            bound: HashMap::new(),
        }));
        let shared = state.clone();
        thread::Builder::new()
            .name("soundboard-wayland-shortcuts".into())
            .spawn(move || {
                async_io::block_on(run(incoming, shared, activate, events, wake));
            })?;
        Ok(Self { requests, state })
    }

    pub fn replace(&self, entries: Vec<Requested>) {
        let _ = self.requests.try_send(entries);
    }

    pub fn status(&self) -> (Status, usize) {
        let state = self.state.lock().unwrap();
        (state.status, state.bound.len())
    }

    pub fn trigger_description(&self, id: u32) -> Option<String> {
        self.state.lock().unwrap().bound.get(&id).cloned()
    }
}

async fn run(
    incoming: async_channel::Receiver<Vec<Requested>>,
    state: Arc<Mutex<State>>,
    activate: Arc<dyn Fn(u32) + Send + Sync>,
    events: Sender<Event>,
    wake: Wake,
) {
    let update_state = |status: Status, bound: HashMap<u32, String>| {
        if status == Status::Active && !bound.is_empty() {
            let _ = events.send(Event::PortalReady(bound.len()));
        }
        *state.lock().unwrap() = State { status, bound };
        wake.request();
    };
    // Older portals use the executable's application identity. Newer portals
    // can associate this connection with the installed desktop entry.
    if let Ok(id) = crate::APP_ID.parse() {
        let _ = ashpd::register_host_app(id).await;
    }

    let Ok(mut next) = incoming.recv().await else {
        return;
    };
    loop {
        // The app restores all clip bindings at startup. Present them in one request.
        async_io::Timer::after(Duration::from_millis(150)).await;
        while let Ok(latest) = incoming.try_recv() {
            next = latest;
        }
        if next.is_empty() {
            update_state(Status::Active, HashMap::new());
        } else {
            update_state(Status::Pending, HashMap::new());
            match listen(&incoming, &next, &update_state, &*activate).await {
                Ok(Some(changed)) => {
                    next = changed;
                    continue;
                }
                Ok(None) => return,
                Err(error) => {
                    update_state(Status::Unavailable, HashMap::new());
                    let _ = events.send(Event::PortalUnavailable(format!("{error:#}")));
                    wake.request();
                }
            }
        }
        let Ok(changed) = incoming.recv().await else {
            return;
        };
        next = changed;
    }
}

enum Signal {
    Replace(Option<Vec<Requested>>),
    Activated(Option<Activated>),
    Changed,
    Closed,
}

async fn listen(
    incoming: &async_channel::Receiver<Vec<Requested>>,
    entries: &[Requested],
    update_state: &impl Fn(Status, HashMap<u32, String>),
    activate: &(dyn Fn(u32) + Send + Sync),
) -> Result<Option<Vec<Requested>>> {
    let portal = GlobalShortcuts::new()
        .await
        .context("The desktop global shortcuts portal is unavailable")?;
    let session = portal.create_session().await?;
    let result = async {
        // Session serializes to the object path returned by the portal.
        let path = serde_json::to_value(&session)?;
        let path = path
            .as_str()
            .context("The desktop returned an invalid session path")?;
        let by_name: HashMap<_, _> = entries
            .iter()
            .map(|entry| (portal_id(entry), entry.key.id()))
            .collect();
        let shortcuts: Vec<_> = entries
            .iter()
            .map(|entry| {
                let trigger = preferred_trigger(entry.key);
                NewShortcut::new(portal_id(entry), &entry.description)
                    .preferred_trigger(trigger.as_deref())
            })
            .collect();
        let mut activated = pin!(portal.receive_activated().await?);
        let mut changed = pin!(portal.receive_shortcuts_changed().await?);
        let mut closed = pin!(session.receive_closed().await?);
        let request = portal.bind_shortcuts(&session, &shortcuts, None).await?;
        let mut bound = approved(request.response()?.shortcuts(), &by_name);
        update_state(Status::Active, bound.clone());
        loop {
            let signal = future::race(
                async { Signal::Replace(incoming.recv().await.ok()) },
                future::race(
                    async { Signal::Activated(activated.next().await) },
                    future::race(
                        async {
                            while let Some(signal) = changed.next().await {
                                if signal.session_handle().as_str() == path {
                                    return Signal::Changed;
                                }
                            }
                            Signal::Closed
                        },
                        async {
                            closed.next().await;
                            Signal::Closed
                        },
                    ),
                ),
            )
            .await;
            match signal {
                Signal::Replace(next) => return Ok(next),
                Signal::Activated(Some(signal)) => {
                    if signal.session_handle().as_str() == path
                        && let Some(id) = by_name.get(signal.shortcut_id())
                    {
                        activate(*id);
                    }
                }
                Signal::Changed => {
                    let request = portal.list_shortcuts(&session).await?;
                    bound = approved(request.response()?.shortcuts(), &by_name);
                    update_state(Status::Active, bound.clone());
                }
                Signal::Activated(None) | Signal::Closed => {
                    bail!("The desktop closed the global shortcut session.");
                }
            }
        }
    }
    .await;
    let _ = session.close().await;
    result
}

fn approved(values: &[Shortcut], by_name: &HashMap<String, u32>) -> HashMap<u32, String> {
    values
        .iter()
        .filter_map(|shortcut| {
            let id = by_name.get(shortcut.id())?;
            let trigger = shortcut.trigger_description().trim();
            (!trigger.is_empty()).then(|| (*id, trigger.to_owned()))
        })
        .collect()
}

fn portal_id(entry: &Requested) -> String {
    format!("{}-{}", entry.id, entry.key)
}

fn preferred_trigger(key: HotKey) -> Option<String> {
    let mut parts = Vec::new();
    for (modifier, label) in [
        (Modifiers::CONTROL, "CTRL"),
        (Modifiers::ALT, "ALT"),
        (Modifiers::SHIFT, "SHIFT"),
        (Modifiers::SUPER, "LOGO"),
    ] {
        if key.mods.contains(modifier) {
            parts.push(label);
        }
    }
    let name = key.key.to_string();
    let lowered;
    let button = if let Some(letter) = name.strip_prefix("Key").filter(|letter| letter.len() == 1) {
        lowered = letter.to_ascii_lowercase();
        &lowered
    } else if let Some(digit) = name.strip_prefix("Digit") {
        digit
    } else if let Some(digit) = name
        .strip_prefix("Numpad")
        .filter(|digit| digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit())
    {
        lowered = format!("KP_{digit}");
        &lowered
    } else if name.starts_with('F') && name[1..].parse::<u8>().is_ok() {
        &name
    } else {
        match key.key {
            Code::Enter => "Return",
            Code::Escape => "Escape",
            Code::Backspace => "BackSpace",
            Code::Delete => "Delete",
            Code::Insert => "Insert",
            Code::Home => "Home",
            Code::End => "End",
            Code::PageUp => "Page_Up",
            Code::PageDown => "Page_Down",
            Code::ArrowLeft => "Left",
            Code::ArrowUp => "Up",
            Code::ArrowRight => "Right",
            Code::ArrowDown => "Down",
            Code::Tab => "Tab",
            Code::Space => "space",
            Code::Backquote => "grave",
            Code::Backslash => "backslash",
            Code::BracketLeft => "bracketleft",
            Code::BracketRight => "bracketright",
            Code::Comma => "comma",
            Code::Equal => "equal",
            Code::Minus => "minus",
            Code::Period => "period",
            Code::Quote => "apostrophe",
            Code::Semicolon => "semicolon",
            Code::Slash => "slash",
            Code::NumpadAdd => "KP_Add",
            Code::NumpadSubtract => "KP_Subtract",
            Code::NumpadMultiply => "KP_Multiply",
            Code::NumpadDivide => "KP_Divide",
            Code::NumpadDecimal => "KP_Decimal",
            Code::NumpadEnter => "KP_Enter",
            Code::NumpadEqual => "KP_Equal",
            Code::PrintScreen => "Print",
            Code::ScrollLock => "Scroll_Lock",
            Code::Pause => "Pause",
            Code::AudioVolumeDown => "XF86AudioLowerVolume",
            Code::AudioVolumeMute => "XF86AudioMute",
            Code::AudioVolumeUp => "XF86AudioRaiseVolume",
            Code::MediaTrackNext => "XF86AudioNext",
            Code::MediaTrackPrevious => "XF86AudioPrev",
            Code::MediaStop => "XF86AudioStop",
            Code::MediaPlayPause | Code::MediaPlay => "XF86AudioPlay",
            Code::MediaPause => "XF86AudioPause",
            _ => return None,
        }
    };
    parts.push(button);
    Some(parts.join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_trigger_names_match_saved_keys() {
        for (saved, expected) in [
            ("Ctrl+Alt+7", "CTRL+ALT+7"),
            ("Ctrl+Shift+A", "CTRL+SHIFT+a"),
            ("Super+Enter", "LOGO+Return"),
            ("Ctrl+Numpad1", "CTRL+KP_1"),
            ("Alt+F9", "ALT+F9"),
        ] {
            assert_eq!(
                preferred_trigger(saved.parse().unwrap()).as_deref(),
                Some(expected)
            );
        }
    }
}
