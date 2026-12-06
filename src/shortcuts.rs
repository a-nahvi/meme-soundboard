#[cfg(target_os = "linux")]
use crate::wayland_shortcuts::{Portal, Requested, Status};
use crate::{
    audio::{Player, Source},
    storage::ClipTrim,
    wake::Wake,
};
use anyhow::{Context, Result, anyhow, bail};
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::Sender,
    },
};
#[cfg(windows)]
use std::{
    collections::VecDeque,
    sync::mpsc,
    thread::{self, JoinHandle},
};
#[cfg(windows)]
use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP,
    },
};

#[derive(Clone)]
pub enum Action {
    Play {
        path: PathBuf,
        id: String,
        title: String,
        trim: Option<ClipTrim>,
    },
    Stop,
}

pub enum Event {
    Playing {
        id: String,
        title: String,
        generation: u64,
    },
    Stopped,
    Captured(String),
    Error(String),
    #[cfg(target_os = "linux")]
    PortalUnavailable(String),
    #[cfg(target_os = "linux")]
    PortalReady(usize),
}

#[derive(Clone)]
struct Binding {
    action: Action,
    text: String,
}

#[derive(Default)]
struct Actions {
    primary: HashMap<u32, Binding>,
    aliases: HashMap<u32, (u32, String)>,
}

type Chord = (Modifiers, Code);

pub struct Shortcuts {
    manager: HotKeyThread,
    registered: HashMap<String, HotKey>,
    aliases: HashMap<Chord, (HotKey, u32)>,
    actions: Arc<Mutex<Actions>>,
    capturing: Arc<AtomicBool>,
    activations: Arc<AtomicU64>,
    #[cfg(target_os = "linux")]
    activate: Arc<dyn Fn(u32) + Send + Sync>,
    #[cfg(target_os = "linux")]
    portal: Option<Portal>,
}

impl Shortcuts {
    pub fn new(
        player: Player,
        updates: Sender<Event>,
        wake: Wake,
        #[cfg(target_os = "linux")] wayland: bool,
    ) -> Result<Self> {
        let manager = HotKeyThread::start(
            #[cfg(target_os = "linux")]
            wayland,
        )
        .context("Can't start shortcuts")?;
        let actions = Arc::new(Mutex::new(Actions::default()));
        let bindings = actions.clone();
        let capturing = Arc::new(AtomicBool::new(false));
        let record = capturing.clone();
        let activations = Arc::new(AtomicU64::new(0));
        let triggered = activations.clone();
        let notify = wake.clone();
        let trigger_updates = updates.clone();
        let activate = Arc::new(move |id| {
            let Some(binding) = bindings.lock().ok().and_then(|map| {
                if let Some((primary, alias_text)) = map.aliases.get(&id) {
                    map.primary.get(primary).map(|binding| Binding {
                        action: binding.action.clone(),
                        text: alias_text.clone(),
                    })
                } else {
                    map.primary.get(&id).cloned()
                }
            }) else {
                return;
            };
            let update = if record.swap(false, Relaxed) && owns_foreground(&notify) {
                Event::Captured(binding.text)
            } else {
                triggered.fetch_add(1, Relaxed);
                match binding.action {
                    Action::Play {
                        path,
                        id,
                        title,
                        trim,
                    } => match player.play(Source::File(path), false, trim) {
                        Ok(generation) => Event::Playing {
                            id,
                            title,
                            generation,
                        },
                        Err(err) => Event::Error(err.to_string()),
                    },
                    Action::Stop => {
                        player.stop();
                        Event::Stopped
                    }
                }
            };
            if trigger_updates.send(update).is_ok() {
                notify.request();
            }
        });
        let on_trigger = activate.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state() == HotKeyState::Pressed {
                on_trigger(event.id());
            }
        }));
        #[cfg(target_os = "linux")]
        let portal = wayland
            .then(|| Portal::start(activate.clone(), updates, wake))
            .transpose()?;
        Ok(Self {
            manager,
            actions,
            capturing,
            activations,
            #[cfg(target_os = "linux")]
            activate,
            #[cfg(target_os = "linux")]
            portal,
            registered: HashMap::new(),
            aliases: HashMap::new(),
        })
    }

    #[cfg(target_os = "linux")]
    pub fn uses_wayland_portal(&self) -> bool {
        self.portal.is_some()
    }

    #[cfg(target_os = "linux")]
    pub fn portal_status(&self) -> Option<Status> {
        self.portal.as_ref().map(|portal| portal.status().0)
    }

    #[cfg(target_os = "linux")]
    pub fn refresh_wayland_portal(&self) {
        let Some(portal) = &self.portal else { return };
        let actions = self.actions.lock().unwrap();
        let entries = self
            .registered
            .iter()
            .filter_map(|(id, key)| {
                let binding = actions.primary.get(&key.id())?;
                let description = match &binding.action {
                    Action::Play { title, .. } => format!("Play {title}"),
                    Action::Stop => "Stop playback".to_owned(),
                };
                Some(Requested {
                    id: id.clone(),
                    key: *key,
                    description,
                })
            })
            .collect();
        portal.replace(entries);
    }

    #[cfg(target_os = "linux")]
    pub fn activate_focused(&self, shortcut: &str) -> bool {
        let Ok(key) = shortcut.parse::<HotKey>() else {
            return false;
        };
        let Some(binding) = self
            .registered
            .values()
            .find(|binding| chord(**binding) == chord(key))
        else {
            return false;
        };
        if self
            .portal
            .as_ref()
            .is_some_and(|portal| portal.trigger_description(binding.id()).is_some())
        {
            return false;
        }
        (self.activate)(binding.id());
        true
    }

    pub fn capture(&self, active: bool) {
        self.capturing.store(active, Relaxed);
    }

    pub fn is_registered(&self, id: &str) -> bool {
        let Some(key) = self.registered.get(id) else {
            return false;
        };
        #[cfg(target_os = "linux")]
        if let Some(portal) = &self.portal {
            return portal.trigger_description(key.id()).is_some();
        }
        let _ = key;
        true
    }

    pub fn status(&self) -> (usize, u64) {
        let count = self.registered.len();
        #[cfg(target_os = "linux")]
        let count = self
            .portal
            .as_ref()
            .map_or(count, |portal| portal.status().1);
        (count, self.activations.load(Relaxed))
    }

    fn available_id(&self) -> Result<u32> {
        // RegisterHotKey reserves IDs above 0xBFFF for shared libraries.
        (1..=0xbfff)
            .find(|id| {
                self.registered.values().all(|key| key.id() != *id)
                    && self.aliases.values().all(|(key, _)| key.id() != *id)
            })
            .context("Too many registered shortcuts")
    }

    fn remove_alias(&mut self, chord: Chord) {
        if let Some((alias, _)) = self.aliases.remove(&chord) {
            let _ = self.manager.request(WorkerCommand::Unregister(alias));
            self.actions
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .aliases
                .remove(&alias.id());
        }
    }

    fn sync_number_pad(&mut self) {
        #[cfg(target_os = "linux")]
        if self.portal.is_some() {
            return;
        }
        let wanted: HashMap<Chord, u32> = self
            .registered
            .values()
            .filter_map(|key| {
                let alias = (key.mods, number_pad_alias(key.key)?);
                if self.registered.values().any(|key| chord(*key) == alias) {
                    return None;
                }
                Some((alias, key.id()))
            })
            .collect();
        let stale: Vec<_> = self
            .aliases
            .iter()
            .filter_map(|(chord, (_, primary))| {
                (wanted.get(chord) != Some(primary)).then_some(*chord)
            })
            .collect();
        for chord in stale {
            self.remove_alias(chord);
        }
        for (chord, primary) in wanted {
            if self.aliases.contains_key(&chord) {
                continue;
            }
            let Ok(id) = self.available_id() else { break };
            let mut alias = HotKey::new(Some(chord.0), chord.1);
            alias.id = id;
            if self.manager.request(WorkerCommand::Register(alias)).is_ok() {
                self.aliases.insert(chord, (alias, primary));
                self.actions
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .aliases
                    .insert(alias.id(), (primary, alias.to_string()));
            }
        }
    }

    pub fn set(
        &mut self,
        id: &str,
        value: &str,
        action: Action,
        save: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let mut requested = if value.trim().is_empty() {
            None
        } else {
            Some(
                value
                    .trim()
                    .parse::<HotKey>()
                    .map_err(|_| anyhow!("That key combination is not supported."))?,
            )
        };
        let previous = self.registered.get(id).copied();
        let changed = previous.map(chord) != requested.map(chord);
        if !changed {
            requested = previous;
        } else if let Some(new) = &mut requested {
            if let Some(existing) = self
                .registered
                .values()
                .find(|key| chord(**key) == chord(*new))
            {
                let binding = self
                    .actions
                    .lock()
                    .ok()
                    .and_then(|map| map.primary.get(&existing.id()).cloned());
                match binding.map(|binding| binding.action) {
                    Some(Action::Play { title, .. }) => {
                        bail!("That shortcut already plays {title}.")
                    }
                    Some(Action::Stop) => bail!("That shortcut is assigned to Stop playback."),
                    None => bail!("That shortcut is already assigned in Soundboard."),
                }
            }
            new.id = self.available_id()?;
            self.remove_alias(chord(*new));
            if let Err(err) = self
                .manager
                .request(WorkerCommand::Register(*new))
                .context("The system couldn't register that shortcut. Try another combination.")
            {
                self.sync_number_pad();
                return Err(err);
            }
        }
        if let Err(err) = save() {
            if changed && let Some(new) = requested {
                let _ = self.manager.request(WorkerCommand::Unregister(new));
                self.sync_number_pad();
            }
            return Err(err);
        }
        if changed && let Some(old) = previous {
            let _ = self.manager.request(WorkerCommand::Unregister(old));
        }
        let mut actions = self.actions.lock().unwrap_or_else(|err| err.into_inner());
        if changed && let Some(old) = previous {
            actions.primary.remove(&old.id());
        }
        if let Some(new) = requested {
            self.registered.insert(id.to_owned(), new);
            actions.primary.insert(
                new.id(),
                Binding {
                    action,
                    text: value.trim().to_owned(),
                },
            );
        } else {
            self.registered.remove(id);
        }
        drop(actions);
        if changed {
            #[cfg(target_os = "linux")]
            if self.portal.is_some() {
                self.refresh_wayland_portal();
                return Ok(());
            }
            self.sync_number_pad();
        }
        Ok(())
    }
}

fn chord(key: HotKey) -> Chord {
    (key.mods, key.key)
}

#[cfg(windows)]
fn owns_foreground(_: &Wake) -> bool {
    crate::update::owns_foreground()
}

#[cfg(target_os = "linux")]
fn owns_foreground(wake: &Wake) -> bool {
    wake.focused()
}

fn number_pad_alias(code: Code) -> Option<Code> {
    Some(match code {
        Code::Digit0 => Code::Numpad0,
        Code::Digit1 => Code::Numpad1,
        Code::Digit2 => Code::Numpad2,
        Code::Digit3 => Code::Numpad3,
        Code::Digit4 => Code::Numpad4,
        Code::Digit5 => Code::Numpad5,
        Code::Digit6 => Code::Numpad6,
        Code::Digit7 => Code::Numpad7,
        Code::Digit8 => Code::Numpad8,
        Code::Digit9 => Code::Numpad9,
        _ => return None,
    })
}

#[cfg(windows)]
const WORKER_MESSAGE: u32 = WM_APP + 1;

enum WorkerCommand {
    Register(HotKey),
    Unregister(HotKey),
    #[cfg(windows)]
    Exit,
}

#[cfg(windows)]
type CommandQueue = Arc<Mutex<VecDeque<(WorkerCommand, Sender<Result<()>>)>>>;

#[cfg(windows)]
struct HotKeyThread {
    id: u32,
    queue: CommandQueue,
    handle: Option<JoinHandle<()>>,
}

#[cfg(windows)]
impl HotKeyThread {
    fn start() -> Result<Self> {
        let queue: CommandQueue = Arc::new(Mutex::new(VecDeque::new()));
        let worker_queue = queue.clone();
        let (ready, started) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("soundboard-hotkeys".into())
            .spawn(move || {
                let manager = match GlobalHotKeyManager::new() {
                    Ok(manager) => manager,
                    Err(err) => {
                        let _ = ready.send(Err(err));
                        return;
                    }
                };
                let mut message = MSG::default();
                // Create the thread's Win32 message queue before reporting readiness.
                unsafe {
                    PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                }
                if ready.send(Ok(unsafe { GetCurrentThreadId() })).is_err() {
                    return;
                }

                while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
                    if message.hwnd.is_null() && message.message == WORKER_MESSAGE {
                        let pending = std::mem::take(
                            &mut *worker_queue.lock().unwrap_or_else(|err| err.into_inner()),
                        );
                        for (command, reply) in pending {
                            let result = match command {
                                WorkerCommand::Register(key) => manager.register(key),
                                WorkerCommand::Unregister(key) => manager.unregister(key),
                                WorkerCommand::Exit => {
                                    let _ = reply.send(Ok(()));
                                    return;
                                }
                            };
                            let _ = reply.send(result.map_err(anyhow::Error::from));
                        }
                    } else {
                        unsafe {
                            DispatchMessageW(&message);
                        }
                    }
                }
                worker_queue
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .clear();
            })?;
        let id = started.recv().context("Shortcut thread didn't start")??;
        Ok(Self {
            id,
            queue,
            handle: Some(handle),
        })
    }

    fn request(&self, command: WorkerCommand) -> Result<()> {
        let (reply, completed) = mpsc::channel();
        let mut queue = self.queue.lock().unwrap_or_else(|err| err.into_inner());
        queue.push_back((command, reply));
        if unsafe { PostThreadMessageW(self.id, WORKER_MESSAGE, 0, 0) } == 0 {
            queue.pop_back();
            return Err(std::io::Error::last_os_error())
                .context("Couldn't contact the Windows shortcut thread");
        }
        drop(queue);
        completed
            .recv()
            .context("The Windows shortcut thread stopped")?
    }
}

#[cfg(windows)]
impl Drop for HotKeyThread {
    fn drop(&mut self) {
        if self.request(WorkerCommand::Exit).is_ok()
            && let Some(handle) = self.handle.take()
        {
            let _ = handle.join();
        }
    }
}

#[cfg(target_os = "linux")]
struct HotKeyThread(Option<GlobalHotKeyManager>);

#[cfg(target_os = "linux")]
impl HotKeyThread {
    fn start(wayland: bool) -> Result<Self> {
        if wayland {
            Ok(Self(None))
        } else {
            Ok(Self(Some(GlobalHotKeyManager::new()?)))
        }
    }

    fn request(&self, command: WorkerCommand) -> Result<()> {
        let Some(manager) = &self.0 else {
            return Ok(());
        };
        match command {
            WorkerCommand::Register(key) => manager.register(key)?,
            WorkerCommand::Unregister(key) => manager.unregister(key)?,
        }
        Ok(())
    }
}
