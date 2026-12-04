use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use palmetto_rt::hot::{self as h, LinkValues, Stamp, Watcher};
use palmetto_rt::layout::{CONFIG_SIZE, HOOK_EXPORT, HOT_DIR, LINK_EXPORT, UNLOAD_EXPORT};
use palmetto_rt::{link, sys};

use crate::Mod;

pub const MAX_MODS: usize = 32;
const CONFIG_FILE: &str = "palmetto.toml";
const HOST_FILE: &str = "palmetto_hotload.dll";

pub fn host(m: &mut Mod) {
    if m.info.description.is_empty() {
        m.description("Loads the mods in the hotreload folder and reloads them when they change");
    }
    let dir = m.setting("hotreload.dir").map(String::from);
    unsafe { *HOST.0.get() = Some(Host::new(dir)) };
    crate::runtime::set_host_step(step);
}

static ENTRIES: [AtomicUsize; MAX_MODS] = [const { AtomicUsize::new(0) }; MAX_MODS];
static STEP_BUSY: AtomicBool = AtomicBool::new(false);

struct HostCell(UnsafeCell<Option<Host>>);
unsafe impl Sync for HostCell {}
static HOST: HostCell = HostCell(UnsafeCell::new(None));

extern "C" fn resume_here() {}

type EntryFn = extern "C" fn();
type UnloadFn = extern "C" fn() -> i32;

fn step() {
    if !STEP_BUSY.swap(true, Ordering::Acquire) {
        if let Some(host) = unsafe { (*HOST.0.get()).as_mut() } {
            host.poll(sys::now_ms());
        }
        STEP_BUSY.store(false, Ordering::Release);
    }
    for e in &ENTRIES {
        let f = e.load(Ordering::Acquire);
        if f != 0 {
            let f: EntryFn = unsafe { core::mem::transmute(f) };
            f();
        }
    }
}

struct HotMod {
    file: String,
    ordinal: usize,
    watcher: Watcher,
    loaded: Option<(u64, u64)>,
    generation: u32,
    unload: Option<UnloadFn>,
    seen: bool,
}

struct Host {
    dir: Vec<u16>,
    shown: String,
    custom: bool,
    game_dir: Vec<u16>,
    mods: Vec<HotMod>,
    next_poll: u64,
    started: bool,
    full_logged: bool,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn stem(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(s, _)| s)
}

impl Host {
    fn new(dir: Option<String>) -> Self {
        Self {
            custom: dir.is_some(),
            shown: dir.clone().unwrap_or_default(),
            dir: dir
                .map(|d| {
                    let mut v = wide(&d);
                    if !matches!(v.last(), Some(&c) if c == b'\\' as u16 || c == b'/' as u16) {
                        v.push(b'\\' as u16);
                    }
                    v
                })
                .unwrap_or_default(),
            game_dir: Vec::new(),
            mods: Vec::new(),
            next_poll: 0,
            started: false,
            full_logged: false,
        }
    }

    fn start(&mut self) {
        self.started = true;
        self.game_dir = sys::exe_dir();
        if !self.custom {
            self.dir = self.game_dir.clone();
            self.dir.extend(wide(HOT_DIR));
            self.dir.push(b'\\' as u16);
        }
        self.shown = String::from_utf16_lossy(&self.dir);
        let d = sys::WidePath::join(&[&self.dir], "");
        if !sys::is_dir(&d) && !sys::create_dir(&d) {
            crate::log!("hot reload: cannot find or create {}", self.shown);
        }
        let mut removed = 0;
        for e in sys::list_dir(&d).unwrap_or_default() {
            if !e.is_dir && e.name.to_ascii_lowercase().starts_with(h::COPY_PREFIX) && sys::delete_file(&self.path(&e.name)) {
                removed += 1;
            }
        }
        crate::log!(
            "hot reload: watching {} every {} ms for mod DLLs (and {CONFIG_FILE}); {removed} old cop{} removed",
            self.shown,
            h::POLL_MS,
            if removed == 1 { "y" } else { "ies" }
        );
    }

    fn path(&self, file: &str) -> sys::WidePath {
        sys::WidePath::join(&[&self.dir], file)
    }

    fn poll(&mut self, now: u64) {
        if now < self.next_poll {
            return;
        }
        self.next_poll = now + h::POLL_MS;
        if !link::is_linked() {
            return;
        }
        if !self.started {
            self.start();
        }
        let listing = sys::list_dir(&sys::WidePath::join(&[&self.dir], "")).unwrap_or_default();
        let config = sys::file_stamp(&sys::WidePath::join(&[&self.game_dir], CONFIG_FILE)).unwrap_or_default();
        for m in &mut self.mods {
            m.seen = false;
        }
        let mut files: Vec<&sys::DirEntry> = listing.iter().filter(|e| !e.is_dir && h::is_mod_file(&e.name)).collect();
        files.sort_by_key(|e| e.name.to_ascii_lowercase());
        for e in files {
            if e.name.eq_ignore_ascii_case(HOST_FILE) {
                continue;
            }
            let i = match self.mods.iter().position(|m| m.file.eq_ignore_ascii_case(&e.name)) {
                Some(i) => i,
                None if self.mods.len() < MAX_MODS => {
                    self.mods.push(HotMod {
                        file: e.name.clone(),
                        ordinal: self.mods.len(),
                        watcher: Watcher::new(),
                        loaded: None,
                        generation: 0,
                        unload: None,
                        seen: false,
                    });
                    self.mods.len() - 1
                }
                None => {
                    if !self.full_logged {
                        self.full_logged = true;
                        crate::log!(
                            "hot reload: more than {MAX_MODS} mods in the folder; {} and later ones are left out",
                            e.name
                        );
                    }
                    continue;
                }
            };
            let sidecar = alloc::format!("{}.toml", stem(&e.name));
            let own = listing
                .iter()
                .find(|s| !s.is_dir && s.name.eq_ignore_ascii_case(&sidecar))
                .map_or((0, 0), |s| (s.size, s.modified));
            let mut st = [0u8; 32];
            for (k, v) in [config.0, config.1, own.0, own.1].iter().enumerate() {
                st[8 * k..8 * k + 8].copy_from_slice(&v.to_le_bytes());
            }
            let stamp = Stamp {
                size: e.size,
                modified: e.modified,
                settings: h::fnv1a(&st),
            };
            self.mods[i].seen = true;
            if self.mods[i].watcher.poll(Some(stamp)) {
                self.mods[i].watcher.done(stamp);
                self.reload(i, stamp.settings, now);
            }
        }
        for i in 0..self.mods.len() {
            if !self.mods[i].seen {
                self.mods[i].watcher.poll(None);
                if self.mods[i].loaded.is_some() {
                    crate::log!("hot reload: {} was removed; stopping it", self.mods[i].file);
                    self.stop(i);
                    self.mods[i].loaded = None;
                }
            }
        }
    }

    fn stop(&mut self, i: usize) {
        ENTRIES[self.mods[i].ordinal].store(0, Ordering::Release);
        if let Some(f) = self.mods[i].unload.take() {
            let code = f();
            if code < 0 {
                crate::log!(
                    "hot reload: {} (generation {}) was busy and is cut off without its unload hooks",
                    self.mods[i].file,
                    self.mods[i].generation
                );
            }
        }
    }

    fn reload(&mut self, i: usize, settings: u64, now: u64) {
        let file = self.mods[i].file.clone();
        let Some(bytes) = sys::read_file(&self.path(&file), h::MAX_DLL) else {
            crate::log!("hot reload: cannot read {file}");
            return;
        };
        let hash = h::fnv1a(&bytes);
        if self.mods[i].loaded == Some((hash, settings)) {
            return;
        }
        let generation = self.mods[i].generation + 1;
        match self.load(i, &bytes, now, generation) {
            Ok((entry, unload, from)) => {
                let why = match self.mods[i].loaded {
                    None => "loaded",
                    Some((old, _)) if old == hash => "settings changed",
                    Some(_) => "new build",
                };
                self.stop(i);
                ENTRIES[self.mods[i].ordinal].store(entry, Ordering::Release);
                let m = &mut self.mods[i];
                m.unload = unload;
                m.generation = generation;
                m.loaded = Some((hash, settings));
                crate::log!(
                    "hot reload: {file} generation {generation} live ({why}, {} KB, from {from}){}",
                    bytes.len() / 1024,
                    if unload.is_none() {
                        "; it has no palmetto_unload (built with an older Palmetto), so it can't clean up when replaced"
                    } else {
                        ""
                    }
                );
            }
            Err(e) => {
                let keep = if self.mods[i].loaded.is_some() {
                    " (the running copy stays)"
                } else {
                    ""
                };
                crate::log!("hot reload: {file} generation {generation} not loaded: {e}{keep}");
            }
        }
    }

    fn load(&mut self, i: usize, bytes: &[u8], now: u64, generation: u32) -> Result<(usize, Option<UnloadFn>, String), String> {
        if !h::is_dll(bytes) {
            return Err(alloc::format!("not a 64-bit DLL ({} bytes)", bytes.len()));
        }
        let file = &self.mods[i].file;
        let sidecar = alloc::format!("{}.toml", stem(file));
        let config = sys::read_file(&self.path(&sidecar), CONFIG_SIZE + 1).unwrap_or_default();
        if config.len() > CONFIG_SIZE {
            return Err(alloc::format!("{sidecar} is over {CONFIG_SIZE} bytes"));
        }
        let slot = h::slot_for(link::slot().1, self.mods[i].ordinal as u16);
        let values = unsafe { LinkValues::from_host(link::raw(), slot, resume_here as EntryFn as usize as u64, &config) }
            .ok_or("the host is not linked")?;

        let copy = h::copy_name(stem(file), generation, now);
        let path = self.path(&copy);
        let written = sys::File::create(&path).is_some_and(|mut f| {
            let ok = f.write(bytes);
            f.flush();
            ok
        });
        if !written {
            sys::delete_file(&path);
            return Err(alloc::format!("cannot write {}{copy}", self.shown));
        }
        let full = alloc::format!("{}{copy}", self.shown);
        let ansi = if full.is_ascii() {
            Some(full.clone())
        } else if !self.custom {
            Some(alloc::format!("{HOT_DIR}\\{copy}"))
        } else {
            None
        };
        let Some(base) = sys::load_library(&path, ansi.as_deref().map(str::as_bytes)) else {
            sys::delete_file(&path);
            return Err(alloc::format!("the game's loader refused {full}"));
        };
        let (link_block, entry, unload) = unsafe {
            (
                h::find_export(base, LINK_EXPORT),
                h::find_export(base, HOOK_EXPORT),
                h::find_export(base, UNLOAD_EXPORT),
            )
        };
        let (Some(link_block), Some(entry)) = (link_block, entry) else {
            return Err(alloc::format!("not a Palmetto mod (no {LINK_EXPORT} and {HOOK_EXPORT} exports)"));
        };
        unsafe { h::fill_link(link_block as *mut u8, &values) }?;
        let unload = unload.map(|f| unsafe { core::mem::transmute::<usize, UnloadFn>(f) });
        Ok((entry, unload, full))
    }
}
