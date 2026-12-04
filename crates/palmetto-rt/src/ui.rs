use alloc::boxed::Box;
use alloc::ffi::CString;
use alloc::vec::Vec;
use core::ffi::c_char;

use palmetto_layout::game::{self as g, movie_component as mc, movie_view as mv, scaleform_store as ss, ui_scene};

use crate::engine::rd;
use crate::link::game_addr;

macro_rules! call {
    ($site:expr, fn($($a:ty),*) $(-> $r:ty)?) => {
        core::mem::transmute::<usize, extern "C" fn($($a),*) $(-> $r)?>(game_addr($site.rva))
    };
}

const SCENE_ID: u32 = 0x5649_5052;
const SCENE_GENERATIONS: u32 = 64;
const SCENE_GENERATION_STRIDE: u32 = 0x1_0000;

unsafe fn ui_extent(mgr: usize) -> Option<(f32, f32)> {
    let count = rd::<u32>(mgr + ui_scene::MGR_SCENE_COUNT).min(256) as usize;
    let array = rd::<usize>(mgr + ui_scene::MGR_SCENES);
    if array == 0 {
        return None;
    }
    (0..count).find_map(|i| {
        let scene = rd::<usize>(array + i * 8);
        let view = if scene == 0 { 0 } else { rd::<usize>(scene + ui_scene::VIEW) };
        if view == 0 {
            return None;
        }
        let (w, h) = (rd::<f32>(view + mv::EXTENT), rd::<f32>(view + mv::EXTENT + 4));
        let ok = |v: f32| v.is_finite() && (1.0..=16384.0).contains(&v);
        (ok(w) && ok(h)).then_some((w, h))
    })
}

#[repr(C, align(16))]
struct ViewParams([u8; mv::PARAMS_SIZE]);

fn view_params(hash: u32, width: f32, height: f32) -> ViewParams {
    let mut params = ViewParams([0u8; mv::PARAMS_SIZE]);
    let mut put = |at: usize, v: [u8; 4]| params.0[at..at + 4].copy_from_slice(&v);
    put(mv::PARAMS_EXTENT, width.to_le_bytes());
    put(mv::PARAMS_EXTENT + 4, height.to_le_bytes());
    put(mv::PARAMS_SCALED_EXTENT, width.to_le_bytes());
    put(mv::PARAMS_SCALED_EXTENT + 4, height.to_le_bytes());
    put(mv::PARAMS_HASH, hash.to_le_bytes());
    put(mv::PARAMS_FLAGS_AT, (mv::PARAMS_FLAGS | mv::PARAMS_FLAG_SIZED).to_le_bytes());
    put(44, 1u32.to_le_bytes());
    put(48, 1u32.to_le_bytes());
    params
}

pub struct Movie {
    _bytes: &'static [u8],
    _reference: Option<Box<[u32; 3]>>,
    store_slot: Option<u32>,
    scene_id: u32,
    view: usize,
    mgr: usize,
    component: usize,
    drawn: bool,
}

unsafe impl Send for Movie {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arg<'a> {
    Null,
    Str(&'a str),
    Int(i32),
    UInt(u32),
    Num(f64),
    Bool(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Undefined,
    Null,
    Bool(bool),
    Int(i32),
    UInt(u32),
    Num(f64),
    Str(alloc::string::String),
    Other(u32),
}

pub struct Release {
    movie: Option<Movie>,
    stage: u8,
}

impl Release {
    pub fn step(&mut self) -> bool {
        let Some(m) = self.movie.as_mut() else { return true };
        unsafe {
            match self.stage {
                0 => {
                    call!(g::UI_SCENE_DESTROY, fn(u32))(m.scene_id);
                    if m.component != 0 {
                        call!(g::GAME_FREE, fn(usize))(m.component);
                        m.component = 0;
                    }
                }
                _ => {
                    let delete: extern "C" fn(usize, u32) = core::mem::transmute(rd::<usize>(rd::<usize>(m.view)));
                    delete(m.view, 1);
                    if let Some(slot) = m.store_slot {
                        let store = game_addr(g::SCALEFORM_STORE);
                        let release: extern "C" fn(usize, u32) =
                            core::mem::transmute(rd::<usize>(rd::<usize>(store) + g::VT_STORE_RELEASE_SLOT as usize));
                        release(store, slot);
                    }
                    self.movie = None;
                    return true;
                }
            }
        }
        self.stage += 1;
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallError {
    NotReady,
    NotAs3,
    BadPath,
    Failed,
}

#[repr(C)]
struct Value {
    managed: [u64; 2],
    object: usize,
    kind: u32,
    _pad: u32,
    data: u64,
    _pad2: u64,
}
const _: () = assert!(core::mem::size_of::<Value>() == mv::VALUE_SIZE);

impl Value {
    fn empty() -> Self {
        Value {
            managed: [u64::MAX; 2],
            object: 0,
            kind: mv::VALUE_UNDEFINED,
            _pad: 0,
            data: 0,
            _pad2: 0,
        }
    }

    unsafe fn take(mut self) -> Out {
        let d = self.data;
        let out = match self.kind & mv::VALUE_TYPE_MASK {
            mv::VALUE_UNDEFINED => Out::Undefined,
            mv::VALUE_NULL => Out::Null,
            mv::VALUE_BOOL => Out::Bool(d & 0xFF != 0),
            mv::VALUE_INT => Out::Int(d as u32 as i32),
            mv::VALUE_UINT => Out::UInt(d as u32),
            mv::VALUE_NUMBER => Out::Num(f64::from_bits(d)),
            mv::VALUE_STRING => {
                let text = if self.kind & mv::VALUE_MANAGED != 0 && d != 0 {
                    rd::<usize>(d as usize)
                } else {
                    d as usize
                };
                Out::Str(c_text(text))
            }
            k => Out::Other(k),
        };
        if self.kind & mv::VALUE_MANAGED != 0 {
            call!(g::GFX_VALUE_RELEASE, fn(*mut Value, u64))(&mut self, d);
        }
        out
    }
}

unsafe fn c_text(p: usize) -> alloc::string::String {
    if p == 0 {
        return alloc::string::String::new();
    }
    let mut n = 0;
    while n < 4096 && *((p + n) as *const u8) != 0 {
        n += 1;
    }
    alloc::string::String::from_utf8_lossy(core::slice::from_raw_parts(p as *const u8, n)).into_owned()
}

fn values(args: &[Arg<'_>]) -> (Vec<Value>, Vec<Option<CString>>) {
    let strings: Vec<Option<CString>> = args
        .iter()
        .map(|a| match a {
            Arg::Str(s) => Some(CString::new(s.replace('\0', "")).unwrap_or_default()),
            _ => None,
        })
        .collect();
    let values = args
        .iter()
        .zip(&strings)
        .map(|(a, s)| {
            let (kind, data) = match a {
                Arg::Null => (mv::VALUE_NULL, 0),
                Arg::Str(_) => (mv::VALUE_STRING, s.as_ref().map_or(0, |s| s.as_ptr() as u64)),
                Arg::Int(i) => (mv::VALUE_INT, *i as u32 as u64),
                Arg::UInt(u) => (mv::VALUE_UINT, *u as u64),
                Arg::Num(n) => (mv::VALUE_NUMBER, n.to_bits()),
                Arg::Bool(b) => (mv::VALUE_BOOL, *b as u64),
            };
            Value {
                kind,
                data,
                ..Value::empty()
            }
        })
        .collect();
    (values, strings)
}

fn movie_scene_id(slot: u16, n: u32) -> u32 {
    SCENE_ID.wrapping_add(0x100 * (slot as u32 + 1)).wrapping_add(n & 0xFF)
}

static NEXT_MOVIE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

impl Movie {
    pub unsafe fn create(bytes: &'static [u8], name: &str, slot: u16) -> Result<Movie, &'static str> {
        let mgr = rd::<usize>(game_addr(g::UI_SCENE_MGR));
        if mgr == 0 {
            return Err("the game's UI isn't up yet");
        }
        let find = call!(g::UI_SCENE_FIND, fn(usize, u32) -> usize);
        let mut scene_id = 0;
        let mut name = alloc::string::String::from(name);
        for generation in 0..SCENE_GENERATIONS {
            let id = SCENE_ID.wrapping_add(slot as u32).wrapping_add(generation * SCENE_GENERATION_STRIDE);
            if find(mgr, id) == mgr + ui_scene::MGR_NONE {
                scene_id = id;
                if generation > 0 {
                    name = alloc::format!("{name}_r{generation}");
                }
                break;
            }
        }
        if scene_id == 0 {
            return Err("the menu scene already exists");
        }
        Self::load(bytes, &name, scene_id)
    }

    pub unsafe fn load_bytes(bytes: &'static [u8], slot: u16) -> Result<Movie, &'static str> {
        let n = NEXT_MOVIE.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        if n >= 0x100 {
            return Err("too many movies");
        }
        let name = alloc::format!("palmetto_movie_{slot}_{n}");
        Self::load(bytes, &name, movie_scene_id(slot, n))
    }

    pub unsafe fn request(name: &str, slot: u16) -> Result<Movie, &'static str> {
        let cname = CString::new(name).map_err(|_| "bad movie name")?;
        let hash = call!(g::HASH32_NS, fn(u32, *const c_char) -> u32)(1, cname.as_ptr());
        Self::request_hash(hash, slot)
    }

    pub unsafe fn request_hash(hash: u32, slot: u16) -> Result<Movie, &'static str> {
        let mgr = rd::<usize>(game_addr(g::UI_SCENE_MGR));
        let movies = rd::<usize>(game_addr(g::MOVIE_MGR));
        if mgr == 0 || movies == 0 {
            return Err("the game's UI isn't up yet");
        }
        let n = NEXT_MOVIE.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        if n >= 0x100 {
            return Err("too many movies");
        }
        let (width, height) = ui_extent(mgr).ok_or("the game has no movie view to take the UI size from yet")?;
        let params = view_params(hash, width, height);
        let view = call!(g::MOVIE_VIEW_REQUEST, fn(usize, *const ViewParams) -> usize)(movies, &params);
        if view == 0 {
            return Err("the game made no view for that movie");
        }
        Self::put_on_scene(mgr, view, movie_scene_id(slot, n), &[], None, None)
    }

    unsafe fn load(bytes: &'static [u8], name: &str, scene_id: u32) -> Result<Movie, &'static str> {
        let store = game_addr(g::SCALEFORM_STORE);
        if rd::<usize>(store) != game_addr(g::SCALEFORM_STORE_VTABLE) {
            return Err("the movie store isn't where this build keeps it");
        }
        let mgr = rd::<usize>(game_addr(g::UI_SCENE_MGR));
        if mgr == 0 {
            return Err("the game's UI isn't up yet");
        }

        let loader = rd::<usize>(store + ss::LOADER);
        if loader == 0 {
            return Err("the game's movie loader isn't up yet");
        }
        let cname = CString::new(name).map_err(|_| "bad movie name")?;
        let mut url = [0u8; 256];
        call!(g::MEMORY_URL, fn(*mut u8, u32, *const u8, i32, u8, *const c_char) -> usize)(
            url.as_mut_ptr(),
            url.len() as u32,
            bytes.as_ptr(),
            bytes.len() as i32,
            0,
            cname.as_ptr(),
        );
        let def = call!(g::GFX_CREATE_MOVIE, fn(usize, u32, *const u8) -> usize)(
            rd::<usize>(loader + ss::LOADER_IMPL),
            rd::<u32>(loader + ss::LOADER_FLAGS),
            url.as_ptr(),
        );
        if def == 0 {
            return Err("the game couldn't load the movie");
        }

        let hash = call!(g::HASH32_NS, fn(u32, *const c_char) -> u32)(1, cname.as_ptr());
        let mut slot = 0u32;
        call!(g::SCALEFORM_STORE_ADD_SLOT, fn(usize, *mut u32, u32, u64) -> usize)(store, &mut slot, hash, 0);
        let entry = call!(g::SCALEFORM_STORE_ENTRY, fn(usize, u32) -> usize)(store, slot);
        if entry == 0 {
            return Err("the movie store had no free slot");
        }
        *((entry + ss::ENTRY_MOVIE_DEF) as *mut usize) = def;

        let (width, height) = ui_extent(mgr).ok_or("the game has no movie view to take the UI size from yet")?;
        let request = ss::REQUEST_LOADED | (rd::<u32>(store + ss::MODULE_BASE) + (slot & ss::SLOT_INDEX_MASK));
        let reference = Box::new([hash, request, mv::PARAMS_FLAGS]);
        let params = view_params(hash, width, height);
        let alloc = call!(g::GAME_ALLOC, fn(usize) -> usize);
        let view = alloc(mv::SIZE);
        if view == 0 {
            return Err("out of memory");
        }
        let pair: [usize; 2] = [&*reference as *const [u32; 3] as usize, 0];
        call!(g::SF_MOVIE_VIEW_CTOR, fn(usize, *const [usize; 2], *const ViewParams) -> usize)(view, &pair, &params);

        Self::put_on_scene(mgr, view, scene_id, bytes, Some(reference), Some(slot))
    }

    unsafe fn put_on_scene(
        mgr: usize,
        view: usize,
        scene_id: u32,
        bytes: &'static [u8],
        reference: Option<Box<[u32; 3]>>,
        store_slot: Option<u32>,
    ) -> Result<Movie, &'static str> {
        let find = call!(g::UI_SCENE_FIND, fn(usize, u32) -> usize);
        if find(mgr, scene_id) != mgr + ui_scene::MGR_NONE {
            return Err("the movie's scene already exists");
        }
        let scene = call!(g::GAME_ALLOC, fn(usize) -> usize)(ui_scene::SIZE);
        if scene == 0 {
            return Err("out of memory");
        }
        let id = scene_id;
        call!(g::UI_SCENE_CTOR, fn(usize, usize, *const u32, u8))(scene, rd::<usize>(mgr + ui_scene::MGR_CTX), &id, ui_scene::KIND_LAYERED);
        *((scene + ui_scene::LAYER) as *mut u32) = ui_scene::LAYER_OVERLAY;
        call!(g::UI_SCENE_SET_VIEW, fn(usize, usize))(scene, view);
        if !call!(g::UI_SCENE_ADD, fn(usize, usize) -> bool)(mgr, scene) {
            return Err("the game refused the scene");
        }
        Ok(Movie {
            _bytes: bytes,
            _reference: reference,
            store_slot,
            scene_id,
            view,
            mgr,
            component: 0,
            drawn: false,
        })
    }

    pub fn show(&mut self) -> Result<(), &'static str> {
        if self.drawn {
            return Ok(());
        }
        if !self.ready() {
            return Err("the movie isn't ready yet");
        }
        unsafe {
            if self.component == 0 {
                let comp = call!(g::GAME_ALLOC, fn(usize) -> usize)(mc::SIZE);
                if comp == 0 {
                    return Err("out of memory");
                }
                call!(g::MOVIE_COMPONENT_CTOR, fn(usize) -> usize)(comp);
                *((comp + mc::VIEW) as *mut usize) = self.view;
                *((comp + mc::CTRL) as *mut usize) = 0;
                *((comp + mc::MODE) as *mut u32) = mc::MODE_VALUE;
                core::ptr::write_bytes((comp + mc::FLAGS) as *mut u8, 0, 3);
                *((comp + mc::ORDER) as *mut i32) = mc::ORDER_ON_TOP;
                self.component = comp;
            }
            call!(g::MOVIE_DRAW_REGISTER, fn(usize, u8))(self.component, 0);
        }
        self.drawn = true;
        Ok(())
    }

    pub fn hide(&mut self) {
        if self.drawn {
            unsafe { call!(g::MOVIE_DRAW_UNREGISTER, fn(usize))(self.component) };
            self.drawn = false;
        }
    }

    pub fn on_screen(&self) -> bool {
        self.drawn
    }

    pub fn ready(&self) -> bool {
        unsafe { rd::<u32>(self.view + mv::STATE) == mv::STATE_READY }
    }

    fn root(&self) -> Result<usize, CallError> {
        unsafe { view_root(self.view) }
    }

    pub fn invoke(&self, path: &str, args: &[Arg<'_>]) -> Option<bool> {
        match self.call(path, args) {
            Ok(_) => Some(true),
            Err(CallError::NotReady) => None,
            Err(_) => Some(false),
        }
    }

    pub fn call(&self, path: &str, args: &[Arg<'_>]) -> Result<Out, CallError> {
        let root = self.root()?;
        let path = CString::new(path).map_err(|_| CallError::BadPath)?;
        let (vals, _strings) = values(args);
        let mut out = Value::empty();
        unsafe {
            let invoke: extern "C" fn(usize, *const c_char, *mut Value, *const Value, u32) -> bool =
                core::mem::transmute(rd::<usize>(rd::<usize>(root) + mv::VT_INVOKE));
            let ok = self.locked(|| invoke(root, path.as_ptr(), &mut out, vals.as_ptr(), vals.len() as u32));
            let got = out.take();
            if ok {
                Ok(got)
            } else {
                Err(CallError::Failed)
            }
        }
    }

    pub fn get(&self, path: &str) -> Result<Out, CallError> {
        let root = self.root()?;
        unsafe { get_at(self.mgr, root, path) }
    }

    pub fn set(&self, path: &str, value: Arg<'_>) -> Result<(), CallError> {
        let root = self.root()?;
        unsafe { set_at(self.mgr, root, path, value) }
    }

    pub fn name_hash(&self) -> u32 {
        unsafe {
            let r = rd::<usize>(self.view + mv::REFERENCE);
            if r == 0 {
                0
            } else {
                rd::<u32>(r)
            }
        }
    }

    pub fn release(mut self) -> Release {
        self.hide();
        unsafe {
            self.locked(|| {
                let scene = call!(g::UI_SCENE_FIND, fn(usize, u32) -> usize)(self.mgr, self.scene_id);
                if scene != 0 && scene != self.mgr + ui_scene::MGR_NONE {
                    call!(g::UI_SCENE_SET_VIEW, fn(usize, usize))(scene, 0);
                }
            });
        }
        Release {
            movie: Some(self),
            stage: 0,
        }
    }

    fn locked<R>(&self, f: impl FnOnce() -> R) -> R {
        unsafe { ui_locked(self.mgr, f) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameMovie {
    pub component: usize,
    pub name: alloc::string::String,
    pub order: i32,
}

pub fn hide_orphan_movies() -> usize {
    let mut found = Vec::new();
    unsafe {
        let lock = game_addr(g::DRAW_LIST_LOCK);
        call!(g::LOCK_ENTER, fn(usize))(lock);
        let list = game_addr(g::DRAW_LIST);
        let count = rd::<u32>(list + 4).min(256) as usize;
        let items = rd::<usize>(list + 8);
        if items != 0 {
            for i in 0..count {
                let c = rd::<usize>(items + 8 * i);
                if c == 0 || rd::<usize>(c) != game_addr(g::MOVIE_COMPONENT_VTABLE) {
                    continue;
                }
                if c_text(rd::<usize>(c + mc::NAME)).is_empty() && rd::<i32>(c + mc::ORDER) == mc::ORDER_ON_TOP {
                    found.push(c);
                }
            }
        }
        call!(g::LOCK_LEAVE, fn(usize))(lock);
        for &c in &found {
            call!(g::MOVIE_DRAW_UNREGISTER, fn(usize))(c);
        }
    }
    found.len()
}

pub fn game_movies() -> Vec<GameMovie> {
    let mut out = Vec::new();
    unsafe {
        let lock = game_addr(g::DRAW_LIST_LOCK);
        call!(g::LOCK_ENTER, fn(usize))(lock);
        let list = game_addr(g::DRAW_LIST);
        let count = rd::<u32>(list + 4).min(256) as usize;
        let items = rd::<usize>(list + 8);
        if items != 0 {
            for i in 0..count {
                let c = rd::<usize>(items + 8 * i);
                if c == 0 || rd::<usize>(c) != game_addr(g::MOVIE_COMPONENT_VTABLE) {
                    continue;
                }
                let name = c_text(rd::<usize>(c + mc::NAME));
                if name.is_empty() {
                    continue;
                }
                out.push(GameMovie {
                    component: c,
                    name,
                    order: rd::<i32>(c + mc::ORDER),
                });
            }
        }
        call!(g::LOCK_LEAVE, fn(usize))(lock);
    }
    out
}

unsafe fn drawn(component: usize) -> bool {
    let list = game_addr(g::DRAW_LIST);
    let count = rd::<u32>(list + 4).min(256) as usize;
    let items = rd::<usize>(list + 8);
    items != 0 && (0..count).any(|i| rd::<usize>(items + 8 * i) == component)
}

pub fn hide_game_movie(m: &GameMovie) {
    if m.component == 0 {
        return;
    }
    unsafe { call!(g::MOVIE_DRAW_UNREGISTER, fn(usize))(m.component) };
}

pub fn show_game_movie(m: &GameMovie) -> bool {
    unsafe {
        if m.component == 0 || rd::<usize>(m.component) != game_addr(g::MOVIE_COMPONENT_VTABLE) {
            return false;
        }
        let lock = game_addr(g::DRAW_LIST_LOCK);
        call!(g::LOCK_ENTER, fn(usize))(lock);
        if !drawn(m.component) {
            call!(g::MOVIE_DRAW_REGISTER, fn(usize, u8))(m.component, rd::<u8>(m.component + mc::REGISTER_FLAG));
        }
        call!(g::LOCK_LEAVE, fn(usize))(lock);
    }
    true
}

unsafe fn view_root(view: usize) -> Result<usize, CallError> {
    if rd::<u32>(view + mv::STATE) != mv::STATE_READY {
        return Err(CallError::NotReady);
    }
    let movie = rd::<usize>(view + mv::MOVIE);
    if movie == 0 {
        return Err(CallError::NotReady);
    }
    let root = rd::<usize>(movie + mv::ROOT);
    if root == 0 {
        return Err(CallError::NotReady);
    }
    if rd::<usize>(root) != game_addr(g::AS3_ROOT_VTABLE) {
        return Err(CallError::NotAs3);
    }
    Ok(root)
}

unsafe fn ui_locked<R>(mgr: usize, f: impl FnOnce() -> R) -> R {
    let lock = mgr + ui_scene::MGR_LOCK;
    call!(g::LOCK_ENTER, fn(usize))(lock);
    let r = f();
    call!(g::LOCK_LEAVE, fn(usize))(lock);
    r
}

unsafe fn get_at(mgr: usize, root: usize, path: &str) -> Result<Out, CallError> {
    let path = CString::new(path).map_err(|_| CallError::BadPath)?;
    let mut out = Value::empty();
    let get: extern "C" fn(usize, *mut Value, *const c_char) -> bool =
        core::mem::transmute(rd::<usize>(rd::<usize>(root) + mv::VT_GET_VARIABLE));
    let ok = ui_locked(mgr, || get(root, &mut out, path.as_ptr()));
    let got = out.take();
    if ok {
        Ok(got)
    } else {
        Err(CallError::Failed)
    }
}

unsafe fn set_at(mgr: usize, root: usize, path: &str, value: Arg<'_>) -> Result<(), CallError> {
    let path = CString::new(path).map_err(|_| CallError::BadPath)?;
    let (vals, _strings) = values(core::slice::from_ref(&value));
    let set: extern "C" fn(usize, *const c_char, *const Value, u32) -> bool =
        core::mem::transmute(rd::<usize>(rd::<usize>(root) + mv::VT_SET_VARIABLE));
    if ui_locked(mgr, || set(root, path.as_ptr(), vals.as_ptr(), 1)) {
        Ok(())
    } else {
        Err(CallError::Failed)
    }
}

unsafe fn game_movie_root(m: &GameMovie) -> Result<(usize, usize), CallError> {
    if m.component == 0 || rd::<usize>(m.component) != game_addr(g::MOVIE_COMPONENT_VTABLE) {
        return Err(CallError::NotReady);
    }
    let view = rd::<usize>(m.component + mc::VIEW);
    let mgr = rd::<usize>(game_addr(g::UI_SCENE_MGR));
    if view == 0 || mgr == 0 {
        return Err(CallError::NotReady);
    }
    Ok((mgr, view_root(view)?))
}

pub fn game_movie_get(m: &GameMovie, path: &str) -> Result<Out, CallError> {
    unsafe {
        let (mgr, root) = game_movie_root(m)?;
        get_at(mgr, root, path)
    }
}

pub fn game_movie_set(m: &GameMovie, path: &str, value: Arg<'_>) -> Result<(), CallError> {
    unsafe {
        let (mgr, root) = game_movie_root(m)?;
        set_at(mgr, root, path, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f32_at(p: &[u8], at: usize) -> f32 {
        f32::from_le_bytes(p[at..at + 4].try_into().unwrap())
    }
    fn u32_at(p: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(p[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn view_params_ask_for_the_game_ui_size() {
        let v = view_params(0xdead_beef, 3840.0, 2160.0);
        assert_eq!(&v as *const ViewParams as usize % 16, 0, "aligned for the game's vector loads");
        let p: &[u8] = &v.0;
        assert_eq!((f32_at(p, mv::PARAMS_EXTENT), f32_at(p, mv::PARAMS_EXTENT + 4)), (3840.0, 2160.0));
        assert_eq!(
            (f32_at(p, mv::PARAMS_SCALED_EXTENT), f32_at(p, mv::PARAMS_SCALED_EXTENT + 4)),
            (3840.0, 2160.0)
        );
        assert_eq!(u32_at(p, mv::PARAMS_HASH), 0xdead_beef);
        assert_eq!(u32_at(p, mv::PARAMS_FLAGS_AT), mv::PARAMS_FLAGS | mv::PARAMS_FLAG_SIZED);
        assert_eq!((u32_at(p, 40), u32_at(p, 44), u32_at(p, 48)), (0, 1, 1));
        assert!(p[mv::PARAMS_POS..mv::PARAMS_EXTENT].iter().all(|&b| b == 0), "drawn at the origin");
    }
}
