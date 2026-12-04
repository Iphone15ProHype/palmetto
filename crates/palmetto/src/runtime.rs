use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{RefCell, UnsafeCell};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use palmetto_rt::config::{Config, Settings};
use palmetto_rt::keys::{self, Hotkeys, Key, KeyPresses, KeyState};
use palmetto_rt::ui;
use palmetto_rt::layout::Link;
use palmetto_rt::{link, log, sys};

use crate::events::{Args, ExportError, ExportInfo, Export, GameEvent, ModEvent};
use crate::game::State;
use palmetto_rt::bus;
use crate::menu::{Event, Input, Menu, MenuHandler, Row, RowKind, View};
use crate::{Error, Game, Mod};

static MENU_MOVIE: &[u8] = include_bytes!("../menu/menu.gfx");

const CONFIG_FILE: &str = "palmetto.toml";
const LOG_FILE: &str = "palmetto.log";
const MAX_CONFIG_FILE: usize = 64 * 1024;
pub const QUEUED_PRESS_MAX_AGE_MS: u64 = 2000;
const HOME_MOVES_LOGGED: u32 = 5;
pub const HOME_STALE_MS: u64 = 500;
const FOREIGN_THREADS_LOGGED: usize = 8;

pub(crate) struct ThreadGate {
    home: u32,
    home_seen: u64,
    pub(crate) moves: u32,
    queued: Vec<(usize, u64)>,
    foreign_seen: Vec<u32>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Admit {
    Run(Vec<usize>),
    Defer { new_thread: bool },
}

impl ThreadGate {
    pub(crate) fn new(home: u32) -> Self {
        Self {
            home,
            home_seen: 0,
            moves: 0,
            queued: Vec::new(),
            foreign_seen: Vec::new(),
        }
    }

    pub(crate) fn admit(&mut self, thread: u32, now: u64, fired: Vec<usize>) -> (Admit, usize) {
        let mut dropped = 0;
        if thread != self.home && now.saturating_sub(self.home_seen) > HOME_STALE_MS {
            self.home = thread;
            self.moves += 1;
        }
        if thread == self.home {
            self.home_seen = now;
        }
        if thread != self.home {
            for i in fired {
                if !self.queued.iter().any(|&(q, _)| q == i) {
                    self.queued.push((i, now));
                }
            }
            let new_thread = !self.foreign_seen.contains(&thread) && self.foreign_seen.len() < FOREIGN_THREADS_LOGGED;
            if new_thread {
                self.foreign_seen.push(thread);
            }
            return (Admit::Defer { new_thread }, dropped);
        }
        let mut run = Vec::new();
        for (i, at) in self.queued.drain(..) {
            if now.saturating_sub(at) > QUEUED_PRESS_MAX_AGE_MS {
                dropped += 1;
            } else if !run.contains(&i) {
                run.push(i);
            }
        }
        for i in fired {
            if !run.contains(&i) {
                run.push(i);
            }
        }
        (Admit::Run(run), dropped)
    }
}

struct Runtime {
    m: Mod,
    handlers: crate::events::Handlers,
    watcher: crate::events::Watcher,
    hotkeys: Hotkeys,
    settings: Settings,
    gate: ThreadGate,
    state: RefCell<State>,
    retries: Vec<(usize, u64)>,
    on_start: Vec<crate::registry::StartFn>,
    on_unload: Vec<crate::registry::StartFn>,
    menu: Option<MenuRuntime>,
    images: ImageRuntime,
}

enum Phase {
    Uninit,
    Running(Box<Runtime>),
    Off,
}

struct MainThread(UnsafeCell<Phase>);
unsafe impl Sync for MainThread {}

static PHASE: MainThread = MainThread(UnsafeCell::new(Phase::Uninit));
static BUSY: AtomicBool = AtomicBool::new(false);

struct ExportTable(UnsafeCell<Vec<Export>>);
unsafe impl Sync for ExportTable {}
static EXPORTS: ExportTable = ExportTable(UnsafeCell::new(Vec::new()));

pub(crate) fn run_export(g: &Game<'_>, name: &str, args: &Args) -> Result<Args, ExportError> {
    let run = unsafe {
        let t = &mut *EXPORTS.0.get();
        let e = t.iter_mut().find(|e| e.name == name).ok_or(ExportError::Missing)?;
        e.run.take().ok_or(ExportError::Running)?
    };
    let mut run = run;
    let from = g.state.borrow().profiler.actions.then(crate::profile::now_us);
    let r = run(g, args);
    if let Some(t) = from {
        let us = crate::profile::now_us().saturating_sub(t);
        g.state.borrow_mut().profiler.add(&alloc::format!("command:{name}"), us);
    }
    unsafe {
        if let Some(e) = (*EXPORTS.0.get()).iter_mut().find(|e| e.name == name) {
            e.run = Some(run);
        }
    }
    r.map_err(|e| ExportError::Failed(alloc::format!("{e}")))
}

pub(crate) fn local_exports(module: &str) -> Vec<ExportInfo> {
    unsafe { &*EXPORTS.0.get() }
        .iter()
        .map(|e| ExportInfo {
            module: module.into(),
            kind: e.kind,
            name: e.name.clone(),
            help: e.help.clone(),
            running: true,
        })
        .collect()
}

unsafe extern "C" fn bus_call(_kind: u32, name: *const u8, name_len: usize, args: *const u8, args_len: usize, out: *mut u8, out_cap: usize, out_len: *mut usize) -> i32 {
    *out_len = 0;
    if BUSY.swap(true, Ordering::Acquire) {
        return bus::CALL_BUSY;
    }
    let code = (|| {
        let Phase::Running(rt) = &*PHASE.0.get() else { return (bus::CALL_NOT_RUNNING, Vec::new()) };
        let Ok(name) = core::str::from_utf8(core::slice::from_raw_parts(name, name_len)) else { return (bus::CALL_NO_EXPORT, Vec::new()) };
        let Some(args) = Args::decode(core::slice::from_raw_parts(args, args_len)) else { return (bus::CALL_BAD_ARGS, Vec::new()) };
        if rt.state.try_borrow_mut().is_err() {
            return (bus::CALL_BUSY, Vec::new());
        }
        let game = Game::new(&rt.state, sys::now_ms());
        match run_export(&game, name, &args) {
            Ok(r) => (bus::CALL_OK, r.encode()),
            Err(ExportError::Missing) => (bus::CALL_NO_EXPORT, Vec::new()),
            Err(ExportError::Running) => (bus::CALL_BUSY, Vec::new()),
            Err(ExportError::Failed(m)) => (bus::CALL_FAILED, m.into_bytes()),
        }
    })();
    BUSY.store(false, Ordering::Release);
    let (code, bytes) = code;
    if bytes.len() > out_cap {
        if code == bus::CALL_FAILED {
            let n = out_cap.min(bytes.len());
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, n);
            *out_len = n;
            return code;
        }
        return bus::CALL_TOO_LARGE;
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
    *out_len = bytes.len();
    code
}

static NAMED: sys::Mutex<Vec<String>> = sys::Mutex::new(Vec::new());
static NAMED_ANY: AtomicBool = AtomicBool::new(false);

pub fn queue_action(name: &[u8]) -> i32 {
    let Ok(name) = core::str::from_utf8(name) else { return -4 };
    if !link::is_linked() {
        return -3;
    }
    if !BUSY.swap(true, Ordering::Acquire) {
        let known = match unsafe { &*PHASE.0.get() } {
            Phase::Uninit => Err(-3),
            Phase::Off => Err(-2),
            Phase::Running(rt) => Ok(rt.m.actions.iter().any(|a| a.name == name)),
        };
        BUSY.store(false, Ordering::Release);
        match known {
            Err(code) => return code,
            Ok(false) => return -1,
            Ok(true) => {}
        }
    }
    NAMED.lock().push(name.into());
    NAMED_ANY.store(true, Ordering::Release);
    0
}

static UNLOAD_REQUESTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn request_unload() {
    UNLOAD_REQUESTED.store(true, Ordering::Release);
}

static ORPHANS_CLEARED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

const UNLOAD_WAIT_MS: u32 = 250;

pub fn unload() -> i32 {
    if !link::is_linked() {
        return 1;
    }
    let mut waited = 0;
    while BUSY.swap(true, Ordering::Acquire) {
        if waited >= UNLOAD_WAIT_MS {
            return -1;
        }
        sys::sleep_ms(1);
        waited += 1;
    }
    let phase = unsafe { &mut *PHASE.0.get() };
    let code = match core::mem::replace(phase, Phase::Off) {
        Phase::Running(mut rt) => {
            rt.unload(sys::now_ms());
            core::mem::forget(rt);
            0
        }
        Phase::Uninit | Phase::Off => 1,
    };
    BUSY.store(false, Ordering::Release);
    code
}

static HOST_STEP: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn set_host_step(f: fn()) {
    HOST_STEP.store(f as usize, Ordering::Release);
}

pub unsafe fn dispatch(link: *const Link, register: fn(&mut Mod), name: &str, version: &str) {
    if BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    let phase = &mut *PHASE.0.get();
    match phase {
        Phase::Uninit => {
            link::install(link);
            *phase = init(register, name, version);
        }
        Phase::Running(rt) => rt.step(sys::now_ms()),
        Phase::Off => {}
    }
    BUSY.store(false, Ordering::Release);
    if UNLOAD_REQUESTED.swap(false, Ordering::AcqRel) {
        let code = unload();
        crate::log!("unloaded from the menu ({code}); the game no longer runs this copy");
    }
    let host = HOST_STEP.load(Ordering::Acquire);
    if host != 0 {
        let f: fn() = core::mem::transmute(host);
        f();
    }
}

fn init(register: fn(&mut Mod), name: &str, version: &str) -> Phase {
    if !link::is_linked() {
        return Phase::Off;
    }
    let mut problems: Vec<String> = Vec::new();
    let (mut cfg, p) = Config::parse(core::str::from_utf8(link::config_text()).unwrap_or(""));
    problems.extend(p.iter().map(|p| alloc::format!("embedded config {p}")));
    let dir = sys::exe_dir();
    let file = sys::read_file(&sys::WidePath::join(&[&dir], CONFIG_FILE), MAX_CONFIG_FILE);
    if let Some(text) = &file {
        let (c, p) = Config::parse(&String::from_utf8_lossy(text));
        problems.extend(p.iter().map(|p| alloc::format!("{CONFIG_FILE} {p}")));
        cfg.merge(c);
    }
    let (settings, bad) = Settings::from_config(&cfg);
    problems.extend(bad);
    let (index, count) = link::slot();
    let log_path = if count > 1 {
        sys::WidePath::join(&[&dir], &alloc::format!("mods\\{name}.log"))
    } else {
        sys::WidePath::join(&[&dir], LOG_FILE)
    };
    log::init(settings.log_file.then_some(&log_path));
    crate::log!(
        "Palmetto {} running {name} {version} (mod {} of {count}); game timestamp {:#010x}",
        env!("CARGO_PKG_VERSION"),
        index + 1,
        link::game_timestamp()
    );
    crate::log!(
        "config: embedded {} bytes, {CONFIG_FILE} {}",
        link::config_text().len(),
        if file.is_some() { "read" } else { "not found" }
    );
    if !settings.enabled {
        crate::log!("palmetto.enabled = false: not running any actions");
        return Phase::Off;
    }

    let (saved, bad) = crate::storage::load_saved(name);
    problems.extend(bad);
    if !saved.is_empty() {
        crate::log!("config: {} saved setting(s) read from mods\\{name}\\{}", saved.len(), crate::storage::SETTINGS_FILE);
    }
    cfg.merge(saved.clone());
    let merged = cfg.clone();
    let mut m = Mod::new(cfg);
    m.info.name = name.into();
    m.info.version = version.into();
    register(&mut m);
    {
        let i = &m.info;
        let by = if i.author.is_empty() { String::new() } else { alloc::format!(" by {}", i.author) };
        let url = if i.url.is_empty() { String::new() } else { alloc::format!(" ({})", i.url) };
        crate::log!("mod: {} {}{by}{url}{}{}", i.name, i.version, if i.description.is_empty() { "" } else { ": " }, i.description);
    }
    problems.append(&mut m.problems);
    let (hotkeys, bad) = m.bindings(count == 1);
    problems.extend(bad);
    for p in &problems {
        crate::log!("config: {p}");
    }
    for (i, a) in m.actions.iter().enumerate() {
        match hotkeys.binding(i) {
            Some(c) => crate::log!("action `{}` on {c}", a.name),
            None => crate::log!("action `{}` (unbound)", a.name),
        }
    }
    let home = sys::thread_id();
    crate::log!("running actions on thread {home} (the thread of the first cheat-input call)");
    let mut m = m;
    let menu = m.menu.take();
    let mut state = State::with_model_wait(settings.model_wait_ms);
    state.info = m.info.clone();
    state.storage = crate::storage::Storage::new(name, merged, saved);
    state.profiler.report_ms = settings.profile_ms;
    state.profiler.actions = settings.profile_actions;
    let on_start = core::mem::take(&mut m.on_start);
    let on_unload = core::mem::take(&mut m.on_unload);
    state.events.zones = core::mem::take(&mut m.zones);
    let handlers = core::mem::take(&mut m.handlers);
    let exports = core::mem::take(&mut m.exports);
    let listed: Vec<(u8, String, String)> = exports.iter().map(|e| (e.kind, e.name.clone(), e.help.clone())).collect();
    unsafe { *EXPORTS.0.get() = exports };
    match bus::Bus::open() {
        Ok(mut b) => {
            match b.register(name, version, bus_call, sys::now_ms()) {
                Some((slot, generation)) => {
                    let list: Vec<(u8, &str, &str)> = listed.iter().map(|(k, n, h)| (*k, n.as_str(), h.as_str())).collect();
                    let n = b.set_exports(&list);
                    if n < list.len() {
                        crate::log!("bus: only {n} of {} exports fit", list.len());
                    }
                    let others = b.mods(sys::now_ms()).iter().filter(|(n, _, run)| *run && n != name).count();
                    crate::log!("bus: at {:#x}, mod slot {slot} (generation {generation}), {n} export(s); {others} other mod(s) running", b.address());
                    state.events.seen = b.next_seq();
                    state.events.bus = Some(b);
                }
                None => crate::log!("bus: every mod slot is taken; events and exports stay inside this mod"),
            }
        }
        Err(e) => crate::log!("bus: not available ({e:?}); events and exports stay inside this mod"),
    }
    Phase::Running(Box::new(Runtime {
        m,
        handlers,
        watcher: Default::default(),
        hotkeys,
        settings,
        gate: ThreadGate::new(home),
        state: RefCell::new(state),
        retries: Vec::new(),
        on_start,
        on_unload,
        menu: menu.map(|(index, handler)| MenuRuntime::new(index, handler)),
        images: ImageRuntime::default(),
    }))
}

impl Runtime {
    fn unload(&mut self, now: u64) {
        crate::log!("unloading: a hot-reload host stops this copy of the mod");
        let game = Game::new(&self.state, now);
        for mut f in core::mem::take(&mut self.on_unload) {
            if let Err(e) = f(&game) {
                crate::log!("unload hook failed: {e}");
            }
        }
        if let Some(mr) = &mut self.menu {
            if mr.prompt.take().is_some() {
                self.state.borrow_mut().prompt_open = false;
            }
            mr.menu.close();
            mr.queued.clear();
            mr.render();
        }
        if let Some(p) = pad_share::page(now) {
            pad_share::set_open(p, false);
        }
        self.images.render(String::new());
        if let Some(b) = &self.state.borrow().events.bus {
            b.set_exports(&[]);
        }
        crate::log!("unloaded");
    }

    fn step(&mut self, now: u64) {
        if let Some(b) = &self.state.borrow().events.bus {
            b.beat(now);
        }
        let table = keys::read_game_keyboard();
        let mut fired = self.hotkeys.poll_at(&table, now);
        if NAMED_ANY.swap(false, Ordering::Acquire) {
            for name in core::mem::take(&mut *NAMED.lock()) {
                match self.m.actions.iter().position(|a| a.name == name) {
                    Some(i) if !fired.contains(&i) => fired.push(i),
                    Some(_) => {}
                    None => crate::log!("no action `{name}` to run"),
                }
            }
        }
        if let Some(mr) = &mut self.menu {
            let open = mr.menu.is_open();
            let page = pad_share::page(now);
            let held = match page {
                Some(p) => pad_share::menu_buttons(p),
                None => pad_buttons(&table),
            };
            if let Some(p) = page {
                pad_share::set_open(p, open);
            }
            if held != 0 && held != mr.pad.prev {
                crate::log!("pad: menu buttons held {held:#04x} (menu {})", if open { "open" } else { "closed" });
            }
            let (toggle, pad_keys) = mr.pad.poll(held, now, open);
            if open {
                if page.is_none() {
                    for c in PAD_BLOCKED {
                        crate::controls::disable_with_related_raw(c);
                    }
                }
                if !mr.pad.blocking {
                    mr.pad.blocking = true;
                    let how = if page.is_some() { "the host holds them back" } else { "game controls disabled" };
                    crate::log!("pad: the D-pad, A, B, LB and RB drive the menu ({how})");
                }
                mr.queued.extend(pad_keys.into_iter().map(|k| (k, false)));
            } else {
                mr.pad.blocking = false;
            }
            if toggle {
                crate::log!("pad: RB + left: {} the menu", if open { "closing" } else { "opening" });
            }
            if toggle && !fired.contains(&mr.index) {
                fired.push(mr.index);
            }
            if mr.menu.is_open() {
                for c in MENU_BLOCKED {
                    crate::controls::disable_with_related_raw(c);
                }
                let shift = table.is_down(Key::Shift);
                mr.queued.extend(mr.presses.poll(&table, now).into_iter().map(|k| (k, shift)));
                fired.retain(|&i| i == mr.index);
            }
        }
        let thread = sys::thread_id();
        let moves = self.gate.moves;
        let (admit, dropped) = self.gate.admit(thread, now, fired);
        if self.gate.moves != moves && self.gate.moves <= HOME_MOVES_LOGGED {
            crate::log!("actions now run on thread {thread} (the previous one stopped calling)");
        }
        if dropped > 0 {
            crate::log!("dropped {dropped} hotkey press(es) queued on another thread for over {QUEUED_PRESS_MAX_AGE_MS} ms");
        }
        let run = match admit {
            Admit::Defer { new_thread } => {
                if new_thread {
                    crate::log!("the cheat-input handler also ran on thread {thread}; presses seen there are queued for the home thread");
                }
                return;
            }
            Admit::Run(run) => run,
        };

        self.state.borrow_mut().service(now);
        if !self.on_start.is_empty() && palmetto_rt::engine::local_ped() != 0 {
            let game = Game::new(&self.state, now);
            for mut f in core::mem::take(&mut self.on_start) {
                if let Err(e) = f(&game) {
                    crate::log!("start hook failed: {e}");
                }
            }
        }
        let timers_from = self.profiling().then(crate::profile::now_us);
        crate::schedule::run_due(&self.state, now);
        if !self.handlers.is_empty() {
            self.deliver(now);
        }
        if let Some(t) = timers_from {
            self.state.borrow_mut().profiler.add("timers", crate::profile::now_us().saturating_sub(t));
        }
        let retries = core::mem::take(&mut self.retries);
        for (i, since) in retries {
            self.run(i, since, now);
        }
        let menu_index = self.menu.as_ref().map(|mr| mr.index);
        for i in run {
            if Some(i) == menu_index {
                self.toggle_menu(now);
            } else if self.menu.as_ref().is_some_and(|mr| mr.menu.is_open()) {
            } else if !self.retries.iter().any(|&(r, _)| r == i) {
                self.run(i, now, now);
            }
        }
        if !ORPHANS_CLEARED.swap(true, core::sync::atomic::Ordering::Relaxed) && link::slot().1 <= 1 {
            let n = ui::hide_orphan_movies();
            if n > 0 {
                crate::log!("took {n} leftover menu movie(s) of an older copy off the screen");
            }
        }
        self.start_prompt(now);
        self.drive_menu(now);
        let spec = crate::textures::image_spec(&self.state.borrow());
        self.images.render(spec);
        let report = self.state.borrow_mut().profiler.due(now);
        if report {
            Game::new(&self.state, now).log_profile();
        }
    }

    fn deliver(&mut self, now: u64) {
        let profiling = self.profiling();
        let game = Game::new(&self.state, now);
        let Runtime { handlers, watcher, .. } = self;
        if !handlers.on.is_empty() {
            let (mut raw, lost) = {
                let mut s = game.state.borrow_mut();
                let local = core::mem::take(&mut s.events.local);
                let mut seen = s.events.seen;
                let (raw, lost) = match &s.events.bus {
                    Some(b) => b.read(&mut seen),
                    None => (Vec::new(), 0),
                };
                s.events.seen = seen;
                let mut all = local;
                all.extend(raw);
                (all, lost)
            };
            if lost > 0 {
                crate::log!("events: {lost} event(s) from other mods were overwritten before this mod read them");
            }
            for r in raw.drain(..) {
                let Some(args) = Args::decode(&r.payload) else { continue };
                let ev = ModEvent { name: r.name, sender: r.sender, args };
                for (name, f) in handlers.on.iter_mut().filter(|(n, _)| n == "*" || *n == ev.name) {
                    let from = profiling.then(crate::profile::now_us);
                    if let Err(e) = f(&game, &ev) {
                        crate::log!("event `{}` handler failed: {e}", ev.name);
                    }
                    if let Some(t) = from {
                        let label = alloc::format!("event:{name}");
                        game.state.borrow_mut().profiler.add(&label, crate::profile::now_us().saturating_sub(t));
                    }
                }
            }
        } else {
            let mut s = game.state.borrow_mut();
            s.events.local.clear();
            if let Some(next) = s.events.bus.as_ref().map(|b| b.next_seq()) {
                s.events.seen = next;
            }
        }
        let (game_paused, entities_paused) = {
            let s = game.state.borrow();
            (s.events.game_paused, s.events.entities_paused)
        };
        if game_paused {
            watcher.reset_player();
        }
        if entities_paused {
            watcher.reset_entities();
        }
        if !handlers.game.is_empty() && !game_paused {
            let mut events: Vec<GameEvent<'_>> = Vec::new();
            watcher.poll(&game, now, &mut events);
            for ev in &events {
                for f in handlers.game.iter_mut() {
                    let from = profiling.then(crate::profile::now_us);
                    if let Err(e) = f(&game, ev) {
                        crate::log!("game event `{}` handler failed: {e}", ev.name());
                    }
                    if let Some(t) = from {
                        let label = alloc::format!("event:{}", ev.name());
                        game.state.borrow_mut().profiler.add(&label, crate::profile::now_us().saturating_sub(t));
                    }
                }
            }
        }
        if (!handlers.created.is_empty() || !handlers.removed.is_empty()) && !entities_paused {
            let mut kinds: Vec<crate::EntityKind> = handlers.created.iter().map(|(k, _)| *k).chain(handlers.removed.iter().map(|(k, _)| *k)).collect();
            kinds.dedup();
            kinds.sort_by_key(|k| *k as u8);
            kinds.dedup();
            let (created, removed) = watcher.scan(&game, now, &kinds);
            for e in &created {
                for (_, f) in handlers.created.iter_mut().filter(|(k, _)| *k == e.kind()) {
                    if let Err(err) = f(&game, e) {
                        crate::log!("entity created handler failed: {err}");
                    }
                }
            }
            for r in &removed {
                for (_, f) in handlers.removed.iter_mut().filter(|(k, _)| *k == r.kind) {
                    if let Err(err) = f(&game, r) {
                        crate::log!("entity removed handler failed: {err}");
                    }
                }
            }
        }
    }

    fn profiling(&self) -> bool {
        self.state.borrow().profiler.actions
    }

    fn toggle_menu(&mut self, now: u64) {
        let Some(mr) = &mut self.menu else { return };
        if mr.menu.is_open() {
            mr.menu.close();
            return;
        }
        let game = Game::new(&self.state, now);
        if mr.failed {
            crate::log!("menu: not opened, it can't be shown (see the earlier `menu:` line)");
            let _ = game.notify("Palmetto: the menu can't be shown in this game build");
            return;
        }
        match mr.handler.open(&game) {
            Ok(page) => {
                mr.menu.open(page);
                mr.presses.sync(&keys::read_game_keyboard());
                mr.queued.clear();
            }
            Err(e) => crate::log!("menu: can't open: {e}"),
        }
    }

    fn start_prompt(&mut self, now: u64) {
        let Some(req) = self.state.borrow_mut().prompt_request.take() else { return };
        let mr = self.menu.get_or_insert_with(|| MenuRuntime::new(usize::MAX, Box::new(NoMenu)));
        let game = Game::new(&self.state, now);
        if mr.failed || mr.menu.is_open() {
            let why = if mr.failed { "the menu can't be shown" } else { "the mod's menu is open" };
            crate::log!("text prompt `{}`: not shown, {why}", req.title);
            if let Err(e) = (req.done)(&game, None) {
                crate::log!("text prompt: the answer's handler failed: {e}");
            }
            return;
        }
        let (p, page) = crate::prompt::Prompt::open(req);
        mr.menu.open(page);
        mr.presses.sync(&keys::read_game_keyboard());
        mr.queued.clear();
        mr.prompt = Some(p);
        self.state.borrow_mut().prompt_open = true;
    }

    fn drive_menu(&mut self, now: u64) {
        let Some(mr) = &mut self.menu else { return };
        let MenuRuntime { handler, menu, queued, prompt, .. } = mr;
        let mut answer: Option<Option<String>> = None;
        if core::mem::take(&mut self.state.borrow_mut().prompt_cancel) && prompt.is_some() {
            menu.close();
            answer = Some(None);
        }
        for (key, shift) in core::mem::take(queued) {
            let Some(input) = Input::from_key(key, shift) else { continue };
            match (menu.input(input), prompt.as_mut()) {
                (Some(event), Some(p)) => {
                    if let Some(a) = p.event(menu, event) {
                        answer = Some(a);
                    }
                }
                (None | Some(Event::Closed), None) => {}
                (Some(event), None) => {
                    let game = Game::new(&self.state, now);
                    if let Err(e) = handler.event(&game, menu, event) {
                        crate::log!("menu: {e}");
                    }
                }
                (None, Some(_)) => {}
            }
            if !menu.is_open() {
                break;
            }
        }
        if let Some(mut p) = prompt.take() {
            if answer.is_none() && menu.is_open() {
                *prompt = Some(p);
            } else {
                self.state.borrow_mut().prompt_open = false;
                let game = Game::new(&self.state, now);
                p.finish(&game, answer.flatten());
            }
        }
        self.state.borrow_mut().menu_page = mr.menu.page().map(|p| p.id);
        mr.render();
    }

    fn run(&mut self, i: usize, since: u64, now: u64) {
        let game = Game::new(&self.state, now);
        let a = &mut self.m.actions[i];
        let from = game.state.borrow().profiler.actions.then(crate::profile::now_us);
        let result = (a.run)(&game);
        if let Some(t) = from {
            let us = crate::profile::now_us().saturating_sub(t);
            game.state.borrow_mut().profiler.add(&alloc::format!("action:{}", a.name), us);
        }
        match result {
            Ok(()) => {
                if since != now {
                    crate::log!("action `{}` done after waiting {} ms", a.name, now - since);
                }
            }
            Err(Error::ModelStreaming) if now.saturating_sub(since) < self.settings.model_wait_ms => {
                if since == now {
                    crate::log!("action `{}`: waiting for a model to stream in", a.name);
                }
                self.retries.push((i, since));
            }
            Err(Error::ModelStreaming) => crate::log!("action `{}` failed: {}", a.name, Error::ModelNotLoaded),
            Err(e) => crate::log!("action `{}` failed: {e}", a.name),
        }
    }
}

#[derive(Default)]
struct ImageRuntime {
    movie: Option<ui::Movie>,
    failed: bool,
    shown: String,
}

impl ImageRuntime {
    fn render(&mut self, spec: String) {
        if spec == self.shown || self.failed {
            return;
        }
        if self.movie.is_none() {
            let (slot, _) = link::slot();
            let name = alloc::format!("palmetto_images_{slot}");
            match unsafe { ui::Movie::create(MENU_MOVIE, &name, slot.wrapping_add(0x100)) } {
                Ok(m) => self.movie = Some(m),
                Err(e) => {
                    crate::log!("images: can't be shown: {e}");
                    self.failed = true;
                    return;
                }
            }
        }
        let Some(movie) = &mut self.movie else { return };
        if !movie.on_screen() {
            if !movie.ready() {
                return;
            }
            if let Err(e) = movie.show() {
                crate::log!("images: can't be shown: {e}");
                self.failed = true;
                return;
            }
        }
        match movie.invoke("root.palmetto_images", &[ui::Arg::Str(&spec)]) {
            None => {}
            Some(ok) => {
                if !ok {
                    crate::log!("images: the movie didn't take the update");
                }
                self.shown = spec;
            }
        }
    }
}

struct MenuRuntime {
    index: usize,
    handler: Box<dyn MenuHandler>,
    menu: Menu,
    presses: KeyPresses,
    queued: Vec<(Key, bool)>,
    movie: Option<ui::Movie>,
    prompt: Option<crate::prompt::Prompt>,
    failed: bool,
    shown: Option<View>,
    pad: PadMenu,
}

const PAD_UP: u8 = 1;
const PAD_DOWN: u8 = 2;
const PAD_LEFT: u8 = 4;
const PAD_A: u8 = 8;
const PAD_B: u8 = 16;
const PAD_LB: u8 = 32;
const PAD_RB: u8 = 64;

use crate::controls::Control;

const PAD_CONTROLS: [(u8, [Control; 2]); 7] = [
    (PAD_UP, [Control::named("INPUT_FRONTEND_UP"), Control::named("INPUT_SCRIPT_PAD_UP")]),
    (PAD_DOWN, [Control::named("INPUT_FRONTEND_DOWN"), Control::named("INPUT_SCRIPT_PAD_DOWN")]),
    (PAD_LEFT, [Control::named("INPUT_FRONTEND_LEFT"), Control::named("INPUT_SCRIPT_PAD_LEFT")]),
    (PAD_A, [Control::named("INPUT_FRONTEND_ACCEPT"), Control::named("INPUT_SCRIPT_RDOWN")]),
    (PAD_B, [Control::named("INPUT_FRONTEND_CANCEL"), Control::named("INPUT_SCRIPT_RRIGHT")]),
    (PAD_LB, [Control::named("INPUT_FRONTEND_LB"), Control::named("INPUT_SCRIPT_LB")]),
    (PAD_RB, [Control::named("INPUT_FRONTEND_RB"), Control::named("INPUT_SCRIPT_RB")]),
];

const PAD_BLOCKED: [Control; 16] = [
    Control::named("INPUT_FRONTEND_UP"),
    Control::named("INPUT_FRONTEND_DOWN"),
    Control::named("INPUT_FRONTEND_LEFT"),
    Control::named("INPUT_FRONTEND_RIGHT"),
    Control::named("INPUT_FRONTEND_ACCEPT"),
    Control::named("INPUT_FRONTEND_CANCEL"),
    Control::named("INPUT_FRONTEND_LB"),
    Control::named("INPUT_FRONTEND_RB"),
    Control::named("INPUT_SCRIPT_PAD_UP"),
    Control::named("INPUT_SCRIPT_PAD_DOWN"),
    Control::named("INPUT_SCRIPT_PAD_LEFT"),
    Control::named("INPUT_SCRIPT_PAD_RIGHT"),
    Control::named("INPUT_SCRIPT_RDOWN"),
    Control::named("INPUT_SCRIPT_RRIGHT"),
    Control::named("INPUT_PHONE"),
    Control::named("INPUT_JUMP"),
];

const MENU_BLOCKED: [Control; 79] = [
    Control::named("INPUT_JUMP"),
    Control::named("INPUT_SPRINT"),
    Control::named("INPUT_ATTACK"),
    Control::named("INPUT_ATTACK2"),
    Control::named("INPUT_AIM"),
    Control::named("INPUT_RELOAD"),
    Control::named("INPUT_DUCK"),
    Control::named("INPUT_COVER"),
    Control::named("INPUT_ENTER"),
    Control::named("INPUT_CONTEXT"),
    Control::named("INPUT_CONTEXT_SECONDARY"),
    Control::named("INPUT_PICKUP"),
    Control::named("INPUT_CLIMB"),
    Control::named("INPUT_DIVE"),
    Control::named("INPUT_TALK"),
    Control::named("INPUT_DETONATE"),
    Control::named("INPUT_PHONE"),
    Control::named("INPUT_MAP"),
    Control::named("INPUT_HUD_SPECIAL"),
    Control::named("INPUT_CHARACTER_WHEEL"),
    Control::named("INPUT_OPEN_WHEEL_MENU"),
    Control::named("INPUT_SELECT_WEAPON"),
    Control::named("INPUT_NEXT_WEAPON"),
    Control::named("INPUT_PREV_WEAPON"),
    Control::named("INPUT_SELECT_NEXT_WEAPON"),
    Control::named("INPUT_SELECT_PREV_WEAPON"),
    Control::named("INPUT_QUICK_SWAP_WEAPON"),
    Control::named("INPUT_WEAPON_WHEEL_NEXT"),
    Control::named("INPUT_MELEE_ATTACK_LIGHT"),
    Control::named("INPUT_MELEE_ATTACK_HEAVY"),
    Control::named("INPUT_MELEE_ATTACK_ALTERNATE"),
    Control::named("INPUT_MELEE_BLOCK"),
    Control::named("INPUT_MELEE_GRAPPLE"),
    Control::named("INPUT_NEXT_CAMERA"),
    Control::named("INPUT_LOOK_BEHIND"),
    Control::named("INPUT_SWITCH_SHOULDER"),
    Control::named("INPUT_AIM_SWITCH_SHOULDER"),
    Control::named("INPUT_INTERACT_LOCKON"),
    Control::named("INPUT_SKIP_CUTSCENE"),
    Control::named("INPUT_MOVE_LR"),
    Control::named("INPUT_MOVE_UD"),
    Control::named("INPUT_MOVE_UP_ONLY"),
    Control::named("INPUT_MOVE_DOWN_ONLY"),
    Control::named("INPUT_MOVE_LEFT_ONLY"),
    Control::named("INPUT_MOVE_RIGHT_ONLY"),
    Control::named("INPUT_VEH_ACCELERATE"),
    Control::named("INPUT_VEH_BRAKE"),
    Control::named("INPUT_VEH_HANDBRAKE"),
    Control::named("INPUT_VEH_EXIT"),
    Control::named("INPUT_VEH_HORN"),
    Control::named("INPUT_VEH_HEADLIGHT"),
    Control::named("INPUT_VEH_DUCK"),
    Control::named("INPUT_VEH_LOOK_BEHIND"),
    Control::named("INPUT_VEH_AIM"),
    Control::named("INPUT_VEH_ATTACK"),
    Control::named("INPUT_VEH_ATTACK2"),
    Control::named("INPUT_VEH_INDICATOR_LEFT"),
    Control::named("INPUT_VEH_INDICATOR_RIGHT"),
    Control::named("INPUT_VEH_RADIO_WHEEL"),
    Control::named("INPUT_VEH_NEXT_RADIO"),
    Control::named("INPUT_VEH_PREV_RADIO"),
    Control::named("INPUT_VEH_MOVE_UP_ONLY"),
    Control::named("INPUT_VEH_MOVE_DOWN_ONLY"),
    Control::named("INPUT_VEH_MOVE_LEFT_ONLY"),
    Control::named("INPUT_VEH_MOVE_RIGHT_ONLY"),
    Control::named("INPUT_FRONTEND_PAUSE"),
    Control::named("INPUT_FRONTEND_PAUSE_ALTERNATE"),
    Control::named("INPUT_FRONTEND_ACCEPT"),
    Control::named("INPUT_FRONTEND_CANCEL"),
    Control::named("INPUT_FRONTEND_UP"),
    Control::named("INPUT_FRONTEND_DOWN"),
    Control::named("INPUT_FRONTEND_LEFT"),
    Control::named("INPUT_FRONTEND_RIGHT"),
    Control::named("INPUT_FRONTEND_X"),
    Control::named("INPUT_FRONTEND_Y"),
    Control::named("INPUT_GAME_MENU_UP"),
    Control::named("INPUT_GAME_MENU_DOWN"),
    Control::named("INPUT_GAME_MENU_LEFT"),
    Control::named("INPUT_GAME_MENU_RIGHT"),
];

fn pad_buttons(table: &impl KeyState) -> u8 {
    let mut held = 0;
    for (bit, controls) in PAD_CONTROLS {
        if controls.iter().any(|&c| crate::controls::held_raw(c)) {
            held |= bit;
        }
    }
    let typed = [
        (PAD_UP, table.is_down(Key::Up)),
        (PAD_DOWN, table.is_down(Key::Down)),
        (PAD_LEFT, table.is_down(Key::Left)),
        (PAD_A, table.is_down(Key::Enter)),
        (PAD_B, table.is_down(Key::Backspace) || table.is_down(Key::Escape)),
    ];
    for (bit, down) in typed {
        if down {
            held &= !bit;
        }
    }
    held
}

mod pad_share {
    use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

    const ADDRESS: usize = 0x5A52_4F58_0000;
    const MAGIC: u32 = 0x5A52_4F58;
    const BUTTONS: usize = 8;
    const MENU_OPEN: usize = 12;
    const HEARTBEAT: usize = 16;
    static STATE: AtomicUsize = AtomicUsize::new(0);

    fn word(page: usize, offset: usize) -> &'static AtomicU32 {
        unsafe { &*((page + offset) as *const AtomicU32) }
    }

    pub fn page(now: u64) -> Option<usize> {
        match STATE.load(Ordering::Relaxed) {
            1 => return Some(ADDRESS),
            0 => {}
            missed if (now as usize) < missed - 2 + 5000 => return None,
            _ => {}
        }
        let found = palmetto_rt::sys::query(ADDRESS).is_some_and(|r| r.writable() && r.base == ADDRESS)
            && word(ADDRESS, 0).load(Ordering::Acquire) == MAGIC;
        if found {
            crate::log!("pad: the host shares the controller with the menu");
        }
        STATE.store(if found { 1 } else { now as usize + 2 }, Ordering::Relaxed);
        found.then_some(ADDRESS)
    }

    pub fn menu_buttons(page: usize) -> u8 {
        let b = word(page, BUTTONS).load(Ordering::Acquire);
        let map = [
            (0x40, super::PAD_UP),
            (0x80, super::PAD_DOWN),
            (0x100, super::PAD_LEFT),
            (0x4, super::PAD_A),
            (0x8, super::PAD_B),
            (0x400, super::PAD_LB),
            (0x800, super::PAD_RB),
        ];
        map.iter().filter(|(bit, _)| b & bit != 0).fold(0, |all, (_, m)| all | m)
    }

    pub fn set_open(page: usize, open: bool) {
        word(page, MENU_OPEN).store(open as u32, Ordering::Release);
        word(page, HEARTBEAT).fetch_add(1, Ordering::AcqRel);
    }
}

#[derive(Default)]
struct PadMenu {
    prev: u8,
    repeat_at: u64,
    blocking: bool,
}

impl PadMenu {
    fn poll(&mut self, held: u8, now: u64, open: bool) -> (bool, Vec<Key>) {
        let down = held & !self.prev;
        self.prev = held;
        let toggle = held & PAD_RB != 0 && down & PAD_LEFT != 0;
        let mut keys = Vec::new();
        if !open || toggle {
            return (toggle, keys);
        }
        let vertical = PAD_UP | PAD_DOWN;
        if down & vertical != 0 {
            keys.push(if down & PAD_UP != 0 { Key::Up } else { Key::Down });
            self.repeat_at = now + 400;
        } else if held & vertical != 0 && now >= self.repeat_at {
            keys.push(if held & PAD_UP != 0 { Key::Up } else { Key::Down });
            self.repeat_at = now + 120;
        }
        if down & PAD_A != 0 {
            keys.push(Key::Enter);
        }
        if down & PAD_B != 0 {
            keys.push(Key::Escape);
        }
        if down & PAD_LB != 0 {
            keys.push(Key::PageUp);
        }
        if down & PAD_RB != 0 && held & PAD_LEFT == 0 {
            keys.push(Key::PageDown);
        }
        (toggle, keys)
    }
}

struct NoMenu;

impl MenuHandler for NoMenu {
    fn open(&mut self, _: &Game<'_>) -> crate::Result<crate::menu::Page> {
        Err(Error::NotFound)
    }
    fn event(&mut self, _: &Game<'_>, _: &mut Menu, _: Event) -> crate::Result<()> {
        Ok(())
    }
}

impl MenuRuntime {
    fn new(index: usize, handler: Box<dyn MenuHandler>) -> Self {
        Self {
            index,
            handler,
            menu: Menu::new(),
            presses: KeyPresses::new(),
            queued: Vec::new(),
            movie: None,
            prompt: None,
            failed: false,
            shown: None,
            pad: PadMenu::default(),
        }
    }

    fn render(&mut self) {
        let view = self.menu.view();
        if view == self.shown || self.failed {
            return;
        }
        if view.is_some() && self.movie.is_none() {
            let (slot, count) = link::slot();
            let name = if count > 1 { alloc::format!("palmetto_menu_{slot}") } else { "palmetto_menu".into() };
            match unsafe { ui::Movie::create(MENU_MOVIE, &name, slot) } {
                Ok(m) => {
                    crate::log!("menu: movie loaded");
                    self.movie = Some(m);
                }
                Err(e) => {
                    crate::log!("menu: can't be shown: {e}");
                    self.failed = true;
                    self.menu.close();
                    return;
                }
            }
        }
        let Some(movie) = &mut self.movie else { return };
        if view.is_some() && !movie.on_screen() {
            if !movie.ready() {
                return;
            }
            match movie.show() {
                Ok(()) => crate::log!("menu: on screen"),
                Err(e) => {
                    crate::log!("menu: can't be shown: {e}");
                    self.failed = true;
                    self.menu.close();
                    return;
                }
            }
        }
        let done = match &view {
            Some(v) => {
                let counter = alloc::format!("{}/{}", v.position, v.count);
                let rows = encode_rows(&v.rows);
                let highlighted = v.highlighted.map_or(-1, |h| h as i32);
                movie.invoke(
                    "root.palmetto_set",
                    &[
                        ui::Arg::Str(&v.title),
                        v.search.as_deref().map_or(ui::Arg::Null, ui::Arg::Str),
                        ui::Arg::Str(&counter),
                        ui::Arg::Str(&rows),
                        ui::Arg::Int(highlighted),
                        ui::Arg::Str(&v.description),
                    ],
                )
            }
            None => movie.invoke("root.palmetto_hide", &[]),
        };
        match done {
            None => {}
            Some(ok) => {
                if !ok {
                    crate::log!("menu: the movie didn't take the update");
                } else if self.shown.is_none() && view.is_some() {
                    crate::log!("menu: shown");
                }
                self.shown = view;
            }
        }
    }
}

fn encode_rows(rows: &[Row]) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let mut out = String::new();
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(match r.kind {
            RowKind::Action => "a",
            RowKind::Submenu => "s",
            RowKind::Toggle(false) => "0",
            RowKind::Toggle(true) => "1",
        });
        out.push('\t');
        out.push_str(&clean(&r.label));
        out.push('\t');
        out.push_str(&clean(&r.detail));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_thread_runs_presses_at_once() {
        let mut g = ThreadGate::new(7);
        assert_eq!(g.admit(7, 0, vec![1, 0]), (Admit::Run(vec![1, 0]), 0));
        assert_eq!(g.admit(7, 1, vec![]), (Admit::Run(vec![]), 0));
    }

    #[test]
    fn other_threads_queue_for_the_home_thread() {
        let mut g = ThreadGate::new(7);
        assert_eq!(g.admit(9, 100, vec![2]), (Admit::Defer { new_thread: true }, 0));
        assert_eq!(
            g.admit(9, 110, vec![2, 3]),
            (Admit::Defer { new_thread: false }, 0),
            "a repeat isn't queued twice"
        );
        assert_eq!(
            g.admit(7, 120, vec![3, 4]),
            (Admit::Run(vec![2, 3, 4]), 0),
            "queued first, no duplicates"
        );
        assert_eq!(g.admit(7, 130, vec![]), (Admit::Run(vec![]), 0), "the queue is emptied");
    }

    #[test]
    fn a_quiet_home_thread_hands_over() {
        let mut g = ThreadGate::new(1);
        assert_eq!(g.admit(1, 100, vec![]).0, Admit::Run(vec![]));
        assert_eq!(g.admit(2, 300, vec![5]).0, Admit::Defer { new_thread: true }, "home seen recently");
        assert_eq!(g.admit(3, 100 + HOME_STALE_MS + 1, vec![]).0, Admit::Run(vec![5]), "takes over, runs the queue");
        assert_eq!(g.moves, 1);
        assert!(matches!(g.admit(1, 700, vec![]).0, Admit::Defer { .. }), "the old home is foreign now");
    }

    #[test]
    fn stale_queued_presses_are_dropped() {
        let mut g = ThreadGate::new(1);
        g.admit(1, 0, vec![]);
        g.admit(2, 0, vec![0]);
        assert_eq!(g.admit(1, QUEUED_PRESS_MAX_AGE_MS + 1, vec![1]), (Admit::Run(vec![1]), 1));
    }

    #[test]
    fn foreign_thread_logging_is_bounded() {
        let mut g = ThreadGate::new(0);
        let new: usize = (1..=20)
            .filter(|&t| g.admit(t, 0, vec![]).0 == Admit::Defer { new_thread: true })
            .count();
        assert_eq!(new, FOREIGN_THREADS_LOGGED);
    }
}
