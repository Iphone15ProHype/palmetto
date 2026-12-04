use alloc::vec::Vec;

use palmetto_layout::game::{self as g, blip, subtitle, ui_msg};
use palmetto_layout::Site;

use super::{plausible, rd, wr, Block};
use crate::link::game_addr;
use crate::math::Vec3;

fn c_text(text: &str, max: usize) -> Vec<u8> {
    let mut s: Vec<u8> = text.bytes().filter(|&b| b != 0).take(max).collect();
    s.push(0);
    s
}

pub fn show_text_for(text: &str, ms: u32) -> bool {
    let queue = unsafe { rd::<usize>(game_addr(g::UI_MSG_QUEUE)) };
    if queue == 0 {
        return false;
    }
    let s = c_text(text, 250);
    game_fn!(g::UI_SHOW_TEXT_TIMED, fn(usize, f32, *const u8))(queue, ms as f32, s.as_ptr());
    true
}

pub fn clear_text() -> bool {
    let queue = unsafe { rd::<usize>(game_addr(g::UI_MSG_QUEUE)) };
    if queue == 0 {
        return false;
    }
    game_fn!(g::UI_CLEAR_KIND, fn(usize, u32))(queue, g::UI_MSG_KIND_TEXT);
    true
}

pub fn show_titled(title: &str, body: &str, secs: f32) -> bool {
    let queue = unsafe { rd::<usize>(game_addr(g::UI_MSG_QUEUE)) };
    if queue == 0 {
        return false;
    }
    let t = c_text(title, 120);
    let b = c_text(body, 250);
    let mut req = Block::<256>::new();
    let r = req.ptr() as usize;
    game_fn!(g::UI_MSG_TITLED_CTOR, fn(usize) -> usize)(r);
    unsafe {
        wr::<f32>(r + ui_msg::DURATION, secs);
        wr::<usize>(r + ui_msg::TITLE, t.as_ptr() as usize);
        wr::<usize>(r + ui_msg::BODY, b.as_ptr() as usize);
        game_fn!(g::UI_MSG_TITLED_PUSH, fn(usize, usize) -> u32)(queue, r);
        wr::<usize>(r + ui_msg::OWNED_0, 0);
        wr::<usize>(r + ui_msg::TITLE, 0);
        wr::<usize>(r + ui_msg::BODY, 0);
        wr::<usize>(r, game_addr(g::UI_MSG_REQ_VT_A));
        wr::<usize>(r + 16, game_addr(g::UI_MSG_REQ_VT_B));
        let sub = rd::<usize>(r + ui_msg::SUB);
        if plausible(sub) {
            let del: extern "C" fn(usize, u8) = core::mem::transmute(rd::<usize>(rd::<usize>(sub)));
            del(sub, 1);
        }
        wr::<usize>(r, game_addr(g::UI_MSG_REQ_VT_BASE));
    }
    game_fn!(g::UI_MSG_REQ_DTOR, fn(usize))(r);
    true
}

pub fn replace_text(label: u32, text: &str, room: usize) -> Result<usize, Option<usize>> {
    const MAX: usize = 4096;
    let p = game_fn!(g::TEXT_GET_STRING, fn(u32, u8) -> *mut u8)(label, 0);
    if p.is_null() || !plausible(p as usize & !7) {
        return Err(None);
    }
    unsafe {
        let mut len = 0;
        while len < MAX && *p.add(len) != 0 {
            len += 1;
        }
        let room = room.max(len);
        let new = text.as_bytes();
        if new.len() > room || new.contains(&0) {
            return Err(Some(room));
        }
        core::ptr::copy_nonoverlapping(new.as_ptr(), p, new.len());
        core::ptr::write_bytes(p.add(new.len()), 0, room - new.len());
        Ok(room)
    }
}

fn subtitle_mgr() -> usize {
    unsafe { rd::<usize>(game_addr(g::SUBTITLE_MGR)) }
}

pub fn show_subtitle(text: &str, ms: u32) -> Option<u32> {
    let mgr = subtitle_mgr();
    if !plausible(mgr) || text.is_empty() {
        return None;
    }
    let s = c_text(text, 1000);
    let mut rec = Block::<{ subtitle::REC_SIZE }>::new();
    game_fn!(g::SUBTITLE_REC_INIT, fn(*mut u8, i32, i32, *const u8, u32, u32) -> *mut u8)(
        rec.ptr(),
        subtitle::KIND,
        ms.min(i32::MAX as u32) as i32,
        s.as_ptr(),
        0,
        subtitle::STYLE,
    );
    Some(game_fn!(g::SUBTITLE_ADD, fn(usize, *mut u8, u8) -> u32)(mgr, rec.ptr(), 0))
}

pub fn remove_subtitle(id: u32) -> bool {
    let mgr = subtitle_mgr();
    if !plausible(mgr) {
        return false;
    }
    game_fn!(g::SUBTITLE_REMOVE, fn(usize, u32, u32))(mgr, id, 0);
    true
}

pub fn blip_mgr() -> usize {
    let m = unsafe { rd::<usize>(game_addr(g::BLIP_MGR)) };
    if plausible(m) {
        m
    } else {
        0
    }
}

pub fn blip_pool_usage() -> Option<(u32, u32)> {
    let pool = unsafe { rd::<usize>(game_addr(g::BLIP_POOL)) };
    if !plausible(pool) {
        return None;
    }
    unsafe { Some((rd::<u32>(pool + blip::POOL_USED), rd::<u32>(pool + blip::POOL_CAPACITY))) }
}

pub fn blip_types() -> Vec<u32> {
    unsafe {
        let table = rd::<usize>(game_addr(g::BLIP_TYPES));
        let n = rd::<u16>(game_addr(g::BLIP_TYPE_COUNT)) as usize;
        if !plausible(table) {
            return Vec::new();
        }
        (0..n).map(|i| rd::<u32>(table + i * blip::TYPE_ENTRY)).collect()
    }
}

pub fn waypoint_blip_type() -> Option<u32> {
    let state = unsafe { rd::<usize>(game_addr(g::MAP_STATE)) };
    plausible(state).then(|| unsafe { rd::<u32>(state + g::MAP_WAYPOINT_TYPE) })
}

pub fn blip_from_id(id: u32) -> usize {
    let mgr = blip_mgr();
    if mgr == 0 || id == 0 {
        return 0;
    }
    let b = game_fn!(g::BLIP_FROM_ID, fn(usize, u32) -> usize)(mgr, id);
    if plausible(b) {
        b
    } else {
        0
    }
}

pub fn create_point_blip(type_hash: u32, at: Vec3) -> Option<u32> {
    let mgr = blip_mgr();
    if mgr == 0 {
        return None;
    }
    let provider = game_fn!(g::GAME_ALLOC, fn(usize) -> usize)(blip::POINT_SIZE);
    if provider == 0 {
        return None;
    }
    unsafe {
        core::ptr::write_bytes(provider as *mut u8, 0, blip::POINT_SIZE);
        wr::<usize>(provider, game_addr(g::BLIP_POINT_VTABLE));
        wr::<u16>(provider + blip::POINT_TAG_AT, blip::POINT_TAG);
        wr::<[f32; 4]>(provider + blip::POINT_POS, [at.x, at.y, at.z, 0.0]);
    }
    take_provider(mgr, type_hash, provider)
}

pub fn move_point_blip(id: u32, to: Vec3) -> bool {
    let b = blip_from_id(id);
    if b == 0 {
        return false;
    }
    unsafe {
        let p = rd::<usize>(b + blip::PROVIDER);
        if !plausible(p) || rd::<usize>(p) != game_addr(g::BLIP_POINT_VTABLE) {
            return false;
        }
        wr::<[f32; 4]>(p + blip::POINT_POS, [to.x, to.y, to.z, 0.0]);
    }
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BlipFields {
    pub id: u32,
    pub type_hash: u32,
    pub applied: u8,
    pub removing: u8,
    pub refs: u8,
    pub provider: usize,
    pub point: Option<[f32; 3]>,
}

pub fn blip_fields(id: u32) -> Option<BlipFields> {
    let b = blip_from_id(id);
    if b == 0 {
        return None;
    }
    unsafe {
        let provider = rd::<usize>(b + blip::PROVIDER);
        let point = (plausible(provider) && rd::<usize>(provider) == game_addr(g::BLIP_POINT_VTABLE)).then(|| {
            let p = rd::<[f32; 4]>(provider + blip::POINT_POS);
            [p[0], p[1], p[2]]
        });
        Some(BlipFields {
            id: rd::<u32>(b + blip::ID),
            type_hash: rd::<u32>(b + blip::TYPE),
            applied: rd::<u8>(b + blip::APPLIED),
            removing: rd::<u8>(b + blip::REMOVING),
            refs: rd::<u8>(b + blip::REFS),
            provider,
            point,
        })
    }
}

pub fn remove_blip(id: u32) -> bool {
    let b = blip_from_id(id);
    if b == 0 {
        return false;
    }
    game_fn!(g::BLIP_REMOVE, fn(usize, usize))(blip_mgr(), b);
    true
}

pub fn create_radius_blip(type_hash: u32, at: Vec3, radius: f32) -> Option<u32> {
    let mgr = blip_mgr();
    if mgr == 0 {
        return None;
    }
    let provider = game_fn!(g::GAME_ALLOC, fn(usize) -> usize)(blip::RADIUS_SIZE);
    if provider == 0 {
        return None;
    }
    unsafe {
        core::ptr::write_bytes(provider as *mut u8, 0, blip::RADIUS_SIZE);
        wr::<usize>(provider, game_addr(g::BLIP_RADIUS_VTABLE));
        wr::<u64>(provider + blip::ENTITY_FLAGS_AT, blip::ENTITY_FLAGS);
        wr::<[f32; 4]>(provider + blip::RADIUS_CENTRE, [at.x, at.y, at.z, 0.0]);
        wr::<[f32; 4]>(provider + blip::RADIUS_EXTENT, [radius; 4]);
        wr::<u16>(provider + blip::RADIUS_TAG_AT, blip::POINT_TAG);
        wr::<u8>(provider + blip::RADIUS_MODE_AT, blip::RADIUS_MODE);
    }
    take_provider(mgr, type_hash, provider)
}

fn take_provider(mgr: usize, type_hash: u32, provider: usize) -> Option<u32> {
    let mut slot = provider;
    let b = game_fn!(g::BLIP_CREATE, fn(usize, u32, *mut usize) -> usize)(mgr, type_hash, &mut slot);
    if slot != 0 {
        unsafe {
            let vt = rd::<usize>(slot);
            let del: extern "C" fn(usize, u8) = core::mem::transmute(rd::<usize>(vt + blip::VT_PROVIDER_DELETE));
            del(slot, 1);
        }
    }
    plausible(b).then(|| unsafe { rd::<u32>(b + blip::ID) })
}

pub fn set_blip_name(id: u32, text: &str) -> bool {
    let b = blip_from_id(id);
    if b == 0 {
        return false;
    }
    let s = c_text(text, 120);
    let mut name = Block::<{ blip::NAME_SIZE }>::new();
    game_fn!(g::BLIP_NAME_FROM_TEXT, fn(*mut u8, *const u8, u8) -> *mut u8)(name.ptr(), s.as_ptr(), 1);
    game_fn!(g::BLIP_SET_NAME, fn(usize, *mut u8))(b, name.ptr());
    game_fn!(g::BLIP_NAME_FREE, fn(*mut u8))(name.ptr());
    true
}

pub fn set_blip_label(id: u32, label: u32) -> bool {
    let b = blip_from_id(id);
    if b == 0 {
        return false;
    }
    let mut name = Block::<{ blip::NAME_SIZE }>::new();
    name.put::<u32>(blip::NAME_LABEL, label);
    game_fn!(g::BLIP_SET_NAME, fn(usize, *mut u8))(b, name.ptr());
    game_fn!(g::BLIP_NAME_FREE, fn(*mut u8))(name.ptr());
    true
}

pub fn set_blip_style(id: u32, style: u32, on: bool) -> bool {
    let b = blip_from_id(id);
    if b == 0 {
        return false;
    }
    if on {
        game_fn!(g::BLIP_ADD_STYLE, fn(usize, u32))(b, style);
    } else {
        game_fn!(g::BLIP_REMOVE_STYLE, fn(usize, u32))(b, style);
    }
    true
}

pub fn blip_styles(id: u32) -> Vec<u32> {
    let b = blip_from_id(id);
    if b == 0 {
        return Vec::new();
    }
    unsafe {
        let n = rd::<u32>(b + blip::STYLE_COUNT).min(64) as usize;
        let p = rd::<usize>(b + blip::STYLES);
        if !plausible(p) {
            return Vec::new();
        }
        (0..n).map(|i| rd::<u32>(p + 4 * i)).collect()
    }
}

pub fn set_blip_type(id: u32, type_hash: u32) -> bool {
    let b = blip_from_id(id);
    b != 0 && game_fn!(g::BLIP_SET_TYPE, fn(usize, u32) -> u8)(b, type_hash) != 0
}

pub fn set_waypoint(x: f32, y: f32, z: f32) -> bool {
    let m = unsafe { rd::<usize>(game_addr(g::WAYPOINT_MGR)) };
    if !plausible(m) {
        return false;
    }
    #[repr(C, align(16))]
    struct Xy([f32; 4]);
    let xy = Xy([x, y, z, 0.0]);
    game_fn!(g::WAYPOINT_SET, fn(usize, *const Xy, f32, usize))(m, &xy, z, 0);
    true
}

pub fn clear_waypoint() -> bool {
    let m = unsafe { rd::<usize>(game_addr(g::WAYPOINT_MGR)) };
    if !plausible(m) {
        return false;
    }
    game_fn!(g::WAYPOINT_CLEAR, fn(usize, u32))(m, 0);
    true
}
