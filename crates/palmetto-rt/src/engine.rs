use alloc::boxed::Box;
use alloc::vec::Vec;

use palmetto_layout::game::{self as g, archetype, entity, inventory as inv, pool, vehicle_params as vp};
use palmetto_layout::Site;

use crate::link::game_addr;
use crate::math::{self, Vec3};

#[inline]
pub unsafe fn rd<T: Copy>(a: usize) -> T {
    core::ptr::read_unaligned(a as *const T)
}

#[inline]
pub unsafe fn wr<T: Copy>(a: usize, v: T) {
    core::ptr::write_unaligned(a as *mut T, v)
}

pub fn plausible(p: usize) -> bool {
    (0x1_0000..0x7FFF_FFFF_0000).contains(&p) && p & 7 == 0
}

macro_rules! game_fn {
    ($site:expr, fn($($a:ty),*) $(-> $r:ty)?) => {{
        let s: Site = $site;
        debug_assert!(s.is_known());
        #[allow(unused_unsafe)]
        let f = unsafe { core::mem::transmute::<usize, extern "C" fn($($a),*) $(-> $r)?>(game_addr(s.rva)) };
        f
    }};
}

#[repr(C, align(16))]
struct Block<const N: usize>([u8; N]);

impl<const N: usize> Block<N> {
    fn new() -> Self {
        Self([0; N])
    }
    fn put<T: Copy>(&mut self, off: usize, v: T) {
        assert!(off + core::mem::size_of::<T>() <= N);
        unsafe { core::ptr::write_unaligned(self.0.as_mut_ptr().add(off) as *mut T, v) }
    }
    fn ptr(&mut self) -> *mut u8 {
        self.0.as_mut_ptr()
    }
}

pub fn local_ped() -> usize {
    unsafe { rd::<usize>(game_addr(g::LOCAL_PLAYER_PED)) }
}

pub unsafe fn entity_id(ent: usize) -> u32 {
    rd::<u32>(ent + entity::ID)
}

pub unsafe fn position(ent: usize) -> Vec3 {
    let b = ent + entity::POSITION;
    let (x, y, z) = (rd::<f32>(b), rd::<f32>(b + 4), rd::<f32>(b + 8));
    let (cx, cy) = (rd::<i16>(b + 12), rd::<i16>(b + 14));
    Vec3::new(x + entity::POSITION_CELL * cx as f32, y + entity::POSITION_CELL * cy as f32, z)
}

pub unsafe fn heading(ent: usize) -> f32 {
    let f = ent + entity::FORWARD;
    math::heading_of(Vec3::new(rd::<f32>(f), rd::<f32>(f + 4), 0.0))
}

pub unsafe fn model_of(ent: usize) -> u64 {
    let arch = rd::<usize>(ent + entity::ARCHETYPE);
    if arch == 0 {
        0
    } else {
        rd::<u64>(arch + archetype::MODEL_HASH)
    }
}

#[repr(C, align(16))]
struct Float4([f32; 4]);

pub unsafe fn set_ped_position(ped: usize, p: Vec3, warp: bool) {
    let vt = rd::<usize>(ped);
    let f: extern "C" fn(usize, *const Float4, u8, u8, u8) = core::mem::transmute(rd::<usize>(vt + g::VT_SET_POSITION as usize));
    let v = Float4([p.x, p.y, p.z, 0.0]);
    f(ped, &v, 1, 1, warp as u8);
}

pub unsafe fn set_entity_position(ent: usize, p: Vec3, warp: bool) -> bool {
    let slot = rd::<usize>(rd::<usize>(ent) + g::VT_SET_POSITION as usize);
    if slot != game_addr(g::ENTITY_SET_POSITION.rva) && slot != game_addr(g::VEHICLE_SET_POSITION.rva) {
        return false;
    }
    let f: extern "C" fn(usize, *const Float4, u8, u8, u8) = core::mem::transmute(slot);
    let v = Float4([p.x, p.y, p.z, 0.0]);
    f(ent, &v, 1, 1, warp as u8);
    true
}

pub unsafe fn set_entity_heading(ent: usize, h: f32) -> bool {
    let slot = rd::<usize>(rd::<usize>(ent) + g::VT_SET_HEADING as usize);
    let known = [g::ENTITY_SET_HEADING.rva, g::CPED_SET_HEADING, g::CVEHICLE_SET_HEADING.rva];
    if !known.iter().any(|&r| slot == game_addr(r)) {
        return false;
    }
    let f: extern "C" fn(usize, f32) = core::mem::transmute(slot);
    f(ent, h);
    true
}

pub unsafe fn set_ped_heading(ped: usize, h: f32) {
    let vt = rd::<usize>(ped);
    let f: extern "C" fn(usize, f32) = core::mem::transmute(rd::<usize>(vt + g::VT_SET_HEADING as usize));
    f(ped, h);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pool {
    Peds,
    Vehicles,
    Objects,
    Buildings,
    VehicleModels,
}

const MAX_SLOTS: usize = 1 << 17;

impl Pool {
    fn global(self) -> u32 {
        match self {
            Pool::Peds => g::PED_POOL,
            Pool::Vehicles => g::VEHICLE_POOL,
            Pool::Objects => g::OBJECT_POOL,
            Pool::Buildings => g::BUILDING_POOL,
            Pool::VehicleModels => g::VEHICLE_MODEL_POOL,
        }
    }

    pub fn of_type(t: u8) -> Option<Pool> {
        use g::entity_type as et;
        match t {
            et::PED => Some(Pool::Peds),
            et::VEHICLE => Some(Pool::Vehicles),
            et::OBJECT => Some(Pool::Objects),
            et::BUILDING => Some(Pool::Buildings),
            _ => None,
        }
    }

    pub fn object(self) -> usize {
        unsafe { rd::<usize>(game_addr(self.global())) }
    }

    fn parts(self) -> Option<(usize, usize, usize, usize)> {
        unsafe {
            let p = self.object();
            if !plausible(p) {
                return None;
            }
            let storage = rd::<usize>(p + pool::STORAGE);
            let stride = rd::<u32>(p + pool::STRIDE) as usize;
            let cap = rd::<u32>(p + pool::CAPACITY) as usize;
            (plausible(storage) && stride != 0).then_some((p, storage, stride, cap.min(MAX_SLOTS)))
        }
    }

    pub fn capacity(self) -> usize {
        self.parts().map_or(0, |(_, _, _, cap)| cap)
    }

    pub fn stride(self) -> usize {
        self.parts().map_or(0, |(_, _, stride, _)| stride)
    }

    pub fn slot_of(self, ptr: usize) -> Option<u32> {
        let (p, storage, stride, cap) = self.parts()?;
        if ptr < storage || !(ptr - storage).is_multiple_of(stride) {
            return None;
        }
        let idx = (ptr - storage) / stride;
        if idx >= cap {
            return None;
        }
        unsafe {
            let flags = rd::<usize>(p + pool::FLAGS);
            if flags == 0 {
                return None;
            }
            let f = rd::<u32>(flags + 4 * idx);
            let mask = rd::<u32>(p + pool::LIVE_MASK);
            ((mask & !f) == 0).then_some(idx as u32 | (f & pool::GENERATION_MASK))
        }
    }

    pub fn raw_handle_of(self, ptr: usize) -> Option<u32> {
        let (p, storage, stride, cap) = self.parts()?;
        if ptr < storage || !(ptr - storage).is_multiple_of(stride) {
            return None;
        }
        let idx = (ptr - storage) / stride;
        if idx >= cap {
            return None;
        }
        unsafe {
            let flags = rd::<usize>(p + pool::FLAGS);
            if flags == 0 {
                return None;
            }
            let f = rd::<u32>(flags + 4 * idx);
            let mask = rd::<u32>(p + pool::LIVE_MASK);
            ((mask & !f) == 0).then_some((idx as u32 & g::fire_slot::HANDLE_INDEX_MASK) | (f & g::fire_slot::HANDLE_FLAGS_MASK))
        }
    }

    pub fn live(self) -> Vec<usize> {
        let Some((p, storage, stride, cap)) = self.parts() else {
            return Vec::new();
        };
        unsafe {
            let flags = rd::<usize>(p + pool::FLAGS);
            if flags == 0 {
                return Vec::new();
            }
            let mask = rd::<u32>(p + pool::LIVE_MASK);
            (0..cap)
                .filter(|&i| mask & !rd::<u32>(flags + 4 * i) == 0)
                .map(|i| storage + stride * i)
                .collect()
        }
    }

    pub fn count(self) -> usize {
        let Some((p, _, _, cap)) = self.parts() else { return 0 };
        unsafe {
            let flags = rd::<usize>(p + pool::FLAGS);
            if flags == 0 {
                return 0;
            }
            let mask = rd::<u32>(p + pool::LIVE_MASK);
            (0..cap).filter(|&i| mask & !rd::<u32>(flags + 4 * i) == 0).count()
        }
    }
}

pub fn type_pool(t: u8) -> usize {
    if t as usize >= g::entity_type::COUNT {
        return 0;
    }
    unsafe { rd::<usize>(game_addr(g::ENTITY_TYPE_POOLS) + 8 * t as usize) }
}

pub fn entity_slot(ptr: usize) -> Option<(Pool, u32)> {
    if !plausible(ptr) {
        return None;
    }
    for pool in [Pool::Peds, Pool::Vehicles, Pool::Objects, Pool::Buildings] {
        if let Some(slot) = pool.slot_of(ptr) {
            return Some((pool, slot));
        }
    }
    None
}

pub unsafe fn entity_type(ent: usize) -> u8 {
    rd::<u8>(ent + entity::TYPE)
}

pub fn entity_from_script_handle(h: [u64; 2]) -> usize {
    if h[0] == 0 {
        return 0;
    }
    game_fn!(g::SCRIPT_HANDLE_TO_ENTITY, fn(*const [u64; 2]) -> usize)(&h)
}

pub unsafe fn basis(ent: usize) -> [Vec3; 3] {
    let row = |off: usize| Vec3::new(rd::<f32>(ent + off), rd::<f32>(ent + off + 4), rd::<f32>(ent + off + 8));
    [row(entity::RIGHT), row(entity::FORWARD), row(entity::UP)]
}

pub unsafe fn health_and_max(ent: usize) -> (f32, f32) {
    let (mut h, mut m) = (0.0f32, 0.0f32);
    game_fn!(g::ENTITY_HEALTH_AND_MAX, fn(usize, *mut f32, *mut f32))(ent, &mut h, &mut m);
    (h, m)
}

pub unsafe fn velocity(ent: usize) -> Option<Vec3> {
    let phys = game_fn!(g::PHYSICS_COMPONENT, fn(u32) -> usize)(entity_id(ent));
    if phys == 0 {
        return None;
    }
    let mut v = Float4([0.0; 4]);
    game_fn!(g::PHYSICS_GET_VELOCITY, fn(usize, *mut Float4))(phys, &mut v);
    Some(Vec3::new(v.0[0], v.0[1], v.0[2]))
}

pub unsafe fn set_velocity(ent: usize, v: Vec3) -> bool {
    let phys = game_fn!(g::PHYSICS_COMPONENT, fn(u32) -> usize)(entity_id(ent));
    if phys == 0 {
        return false;
    }
    let f = Float4([v.x, v.y, v.z, 0.0]);
    game_fn!(g::PHYSICS_SET_VELOCITY, fn(usize, *const Float4))(phys, &f);
    true
}

pub unsafe fn delete_vehicle(veh: usize) -> bool {
    if game_fn!(g::ENTITY_SCRIPT_OWNER, fn(usize) -> usize)(veh) != 0
        || game_fn!(g::VEHICLE_NONRANDOM_OCCUPANT, fn(u32) -> bool)(entity_id(veh))
    {
        return false;
    }
    game_fn!(g::VEHICLE_DELETE, fn(usize, u32))(veh, 0);
    true
}

pub unsafe fn delete_ambient_ped(ped: usize) -> bool {
    if !is_ambient(ped) || !game_fn!(g::PED_CAN_BE_DELETED, fn(usize, u8, u8, u8, u8, u8, u8) -> bool)(ped, 0, 0, 0, 0, 0, 0) {
        return false;
    }
    delete_ped(ped);
    true
}

pub unsafe fn is_pickup(obj: usize) -> bool {
    game_fn!(g::PICKUP_COMPONENT, fn(u32) -> usize)(entity_id(obj)) != 0
}

pub fn clock() -> (u32, u32) {
    unsafe {
        let c = game_addr(g::GAME_CLOCK);
        (rd::<u32>(c + g::CLOCK_HOUR), rd::<u32>(c + g::CLOCK_MINUTE))
    }
}

pub fn set_clock(hour: u32, minute: u32) {
    game_fn!(g::CLOCK_SET_TIME, fn(i32, i32, i32))(hour as i32, minute as i32, 0);
}

pub fn clock_frozen() -> bool {
    unsafe { rd::<u8>(game_addr(g::CLOCK_PAUSED_BY_SCRIPT)) & 1 != 0 }
}

pub fn set_clock_frozen(frozen: bool) {
    unsafe { *(game_addr(g::CLOCK_PAUSED_BY_SCRIPT) as *mut u8) = frozen as u8 };
}

pub fn weather_types() -> Vec<u32> {
    unsafe {
        let count = rd::<u32>(game_addr(g::WEATHER_COUNT)) as usize;
        let types = rd::<usize>(game_addr(g::WEATHER_TYPES));
        if types == 0 {
            return Vec::new();
        }
        (0..count.min(512)).map(|i| rd::<u32>(types + g::WEATHER_TYPE_SIZE * i)).collect()
    }
}

pub fn weather_index(hash: u32) -> Option<u32> {
    let idx = game_fn!(g::WEATHER_INDEX, fn(u32) -> i32)(hash);
    u32::try_from(idx).ok().filter(|&i| (i as usize) < weather_types().len())
}

pub fn persisting_weather_index() -> Option<u32> {
    u32::try_from(unsafe { rd::<i32>(game_addr(g::WEATHER_PERSIST)) }).ok()
}

pub fn persisting_weather() -> Option<u32> {
    unsafe {
        let i = rd::<i32>(game_addr(g::WEATHER_PERSIST));
        let types = weather_types();
        usize::try_from(i).ok().and_then(|i| types.get(i).copied())
    }
}

pub fn set_weather(hash: u32) -> bool {
    let Some(idx) = weather_index(hash) else { return false };
    game_fn!(g::WEATHER_RESET_FORCED, fn(u8))(1);
    game_fn!(g::WEATHER_SET_NOW_PERSIST, fn(u32, u8))(idx, 0);
    true
}

pub fn clear_weather() {
    game_fn!(g::WEATHER_CLEAR_PERSIST, fn())();
}

pub fn set_time_scale(scale: f32) -> bool {
    if unsafe { rd::<u8>(game_addr(g::TIME_WARP_BLOCKED)) } != 0 {
        return false;
    }
    game_fn!(g::TIME_SCALE_SET, fn(f32))(scale.clamp(0.05, 1.0));
    true
}

pub fn waypoint() -> Option<(f32, f32)> {
    unsafe {
        let m = rd::<usize>(game_addr(g::WAYPOINT_MGR));
        if m == 0 || (rd::<usize>(m + g::waypoint::BLIP) == 0 && rd::<u8>(m + g::waypoint::SET_FLAG) == 0) {
            return None;
        }
        let (x, y) = (rd::<f32>(m + g::waypoint::X), rd::<f32>(m + g::waypoint::Y));
        (x.is_finite() && y.is_finite()).then_some((x, y))
    }
}

pub fn terrain_height(x: f32, y: f32) -> Option<f32> {
    let h = game_fn!(g::HEIGHTMAP_HEIGHT, fn(f32, f32) -> f32)(x, y);
    (h != 0.0 && h.is_finite()).then_some(h)
}

pub fn ground_z(from: Vec3) -> Option<f32> {
    #[repr(C, align(16))]
    struct Float4([f32; 4]);
    let pos = Float4([from.x, from.y, from.z, 0.0]);
    let mut z = 0.0f32;
    let mut normal = Float4([0.0; 4]);
    let found = game_fn!(g::GROUND_Z, fn(*const Float4, *mut f32, *mut Float4) -> bool)(&pos, &mut z, &mut normal);
    (found && z.is_finite()).then_some(z)
}

pub unsafe fn is_ambient(ent: usize) -> bool {
    let population = (rd::<u32>(ent + g::ENTITY_POPULATION) >> 18) & 0xF;
    (1..=5).contains(&population) && game_fn!(g::ENTITY_SCRIPT_OWNER, fn(usize) -> usize)(ent) == 0
}

pub unsafe fn clear_area(center: Vec3, radius: f32, player: usize, keep: usize) -> (u32, u32) {
    const MAX_VEHICLES: u32 = 30;
    const MAX_PEDS: u32 = 10;
    let r2 = radius * radius;
    let near = |e: usize| {
        let p = position(e);
        let (dx, dy, dz) = (p.x - center.x, p.y - center.y, p.z - center.z);
        dx * dx + dy * dy + dz * dz <= r2
    };
    let (mut vehicles, mut peds) = (0, 0);
    let delete_vehicle = game_fn!(g::VEHICLE_DELETE, fn(usize, u32));
    let occupied = game_fn!(g::VEHICLE_NONRANDOM_OCCUPANT, fn(u32) -> bool);
    for v in Pool::Vehicles.live() {
        if vehicles >= MAX_VEHICLES {
            break;
        }
        if v != keep && near(v) && is_ambient(v) && !occupied(entity_id(v)) {
            delete_vehicle(v, 0);
            vehicles += 1;
        }
    }
    let deletable = game_fn!(g::PED_CAN_BE_DELETED, fn(usize, u8, u8, u8, u8, u8, u8) -> bool);
    let delete_ped = game_fn!(g::PED_DELETE, fn(usize, u8));
    for p in Pool::Peds.live() {
        if peds >= MAX_PEDS {
            break;
        }
        if p != player && near(p) && is_ambient(p) && deletable(p, 0, 0, 0, 0, 0, 0) {
            delete_ped(p, 0);
            peds += 1;
        }
    }
    (vehicles, peds)
}

pub unsafe fn repair_vehicle(veh: usize) {
    game_fn!(g::VEHICLE_REQUEST_FIX, fn(usize))(veh);
    let parts = game_fn!(g::VEHICLE_PART_HEALTH, fn(u32) -> usize)(entity_id(veh));
    if parts != 0 {
        let count = rd::<u32>(parts + g::VEH_PARTS_COUNT) as usize;
        let list = rd::<usize>(parts + g::VEH_PARTS);
        if list != 0 {
            let restore = game_fn!(g::VEHICLE_PART_RESTORE, fn(usize));
            for i in 0..count.min(256) {
                restore(list + g::VEH_PART_SIZE * i);
            }
        }
    }
    let drawable = rd::<usize>(veh + g::ENTITY_DRAWABLE);
    if drawable != 0 {
        let params = game_fn!(g::ENTITY_SHADER_PARAMS, fn(usize) -> usize)(drawable);
        if params != 0 {
            game_fn!(g::SHADER_SET_DIRT, fn(usize, f32, u8))(params, 0.0, 0);
        }
    }
}

pub fn view_mode() -> Option<u32> {
    let state = game_fn!(g::VIEW_MODE_STATE, fn() -> usize)();
    (state != 0).then(|| unsafe { rd::<u32>(state + g::VIEW_MODE) })
}

pub fn set_view_mode(mode: u32) -> bool {
    let state = game_fn!(g::VIEW_MODE_STATE, fn() -> usize)();
    if state == 0 {
        return false;
    }
    unsafe {
        let now = rd::<u32>(state + g::VIEW_MODE);
        if now != mode {
            *((state + g::VIEW_MODE_PREVIOUS) as *mut u32) = now;
            *((state + g::VIEW_MODE) as *mut u32) = mode;
        }
    }
    true
}

pub unsafe fn vehicle_dirt(veh: usize) -> Option<f32> {
    let drawable = rd::<usize>(veh + g::ENTITY_DRAWABLE);
    if drawable == 0 {
        return None;
    }
    let params = game_fn!(g::ENTITY_SHADER_PARAMS, fn(usize) -> usize)(drawable);
    (params != 0).then(|| rd::<f32>(params + g::SHADER_DIRT))
}

pub unsafe fn vehicle_top_speed_pct(veh: usize) -> Option<f32> {
    let c = game_fn!(g::VEHICLE_DAMAGE_COMPONENT, fn(u32) -> usize)(entity_id(veh));
    (c != 0).then(|| rd::<f32>(c + g::VEH_TOP_SPEED_PCT))
}

pub unsafe fn flip_upright(veh: usize) -> bool {
    let vt = rd::<usize>(veh);
    let slot = rd::<usize>(vt + g::VT_SET_HEADING as usize);
    if slot != game_addr(g::CVEHICLE_SET_HEADING.rva) {
        return false;
    }
    let heading = heading(veh);
    let set_heading: extern "C" fn(usize, f32) = core::mem::transmute(slot);
    set_heading(veh, heading);
    game_fn!(g::VEHICLE_PLACE_ON_GROUND, fn(usize))(veh);
    true
}

pub unsafe fn set_forward_speed(veh: usize, speed: f32) -> bool {
    #[repr(C, align(16))]
    struct Float4([f32; 4]);
    let phys = game_fn!(g::PHYSICS_COMPONENT, fn(u32) -> usize)(entity_id(veh));
    if phys == 0 {
        return false;
    }
    let f = rd::<[f32; 4]>(veh + entity::FORWARD);
    let v = Float4([f[0] * speed, f[1] * speed, f[2] * speed, 0.0]);
    game_fn!(g::PHYSICS_SET_VELOCITY, fn(usize, *const Float4))(phys, &v);
    true
}

pub unsafe fn vehicle_damage_proof(veh: usize) -> Option<u8> {
    let hc = game_fn!(g::HEALTH_COMPONENT, fn(u32) -> usize)(entity_id(veh));
    (hc != 0).then(|| rd::<u8>(hc + g::VEH_DAMAGE_PROOF))
}

pub unsafe fn set_vehicle_damage_proof(veh: usize, bits: u8) -> bool {
    let world = rd::<usize>(game_addr(g::ECS_WORLD));
    if world == 0 {
        return false;
    }
    let hc = game_fn!(g::HEALTH_COMPONENT_CREATE, fn(usize, usize) -> usize)(world, veh);
    if hc == 0 {
        return false;
    }
    let b = (hc + g::VEH_DAMAGE_PROOF) as *mut u8;
    *b = (*b & !g::VEH_DAMAGE_PROOF_ALL) | (bits & g::VEH_DAMAGE_PROOF_ALL);
    true
}

pub unsafe fn death_state(ped: usize) -> u8 {
    game_fn!(g::PED_DEATH_STATE, fn(u32) -> u8)(entity_id(ped))
}

pub unsafe fn heal(ped: usize) -> bool {
    match death_state(ped) {
        s if s >= g::death_state::DYING => return false,
        g::death_state::DOWNED => {
            game_fn!(g::PED_REVIVE_DOWNED, fn(usize))(ped);
            game_fn!(g::PED_SET_DOWNED, fn(usize, u32))(ped, 0);
        }
        _ => {}
    }
    let max = game_fn!(g::PED_GET_MAX_HEALTH, fn(usize) -> f32)(ped);
    game_fn!(g::PED_SET_HEALTH, fn(usize, f32, u8))(ped, max, 1);
    true
}

pub unsafe fn set_infinite_ammo(ped: usize, on: bool) -> bool {
    let inv = inventory(ped);
    if inv == 0 {
        return false;
    }
    game_fn!(g::INV_SET_INFINITE_CLIP, fn(usize, u8))(inv + inv::QUERY, on as u8);
    game_fn!(g::INV_SET_INFINITE_AMMO, fn(usize, u8))(inv + inv::QUERY, on as u8);
    let comp = game_fn!(g::PED_COMPONENT_15, fn(usize) -> usize)(ped);
    if comp != 0 {
        let flags = (comp + g::PED_COMP15_FLAGS) as *mut u32;
        let bit = g::PED_COMP15_INFINITE_CLIP;
        *flags = if on { *flags | bit } else { *flags & !bit };
    }
    true
}

pub unsafe fn infinite_stamina(ped: usize) -> bool {
    game_fn!(g::PED_INFINITE_STAMINA, fn(usize) -> bool)(ped)
}

pub unsafe fn set_infinite_stamina(ped: usize, on: bool) {
    game_fn!(g::PED_SET_CONFIG_FLAG, fn(usize, u32, u8))(ped, g::CONFIG_FLAG_INFINITE_STAMINA, on as u8);
}

pub unsafe fn set_run_multiplier(ped: usize, mult: f32) -> bool {
    let comp = game_fn!(g::PED_COMPONENT_51, fn(u32) -> usize)(entity_id(ped));
    if comp == 0 {
        return false;
    }
    *((comp + g::PLAYER_RUN_MULTIPLIER) as *mut f32) = mult.clamp(0.0, g::RUN_MULTIPLIER_MAX);
    true
}

pub unsafe fn ragdoll_blocked(ped: usize) -> Option<bool> {
    let comp = game_fn!(g::RAGDOLL_COMPONENT, fn(u32) -> usize)(entity_id(ped));
    (comp != 0).then(|| rd::<u32>(comp + g::RAGDOLL_BLOCK_FLAGS) & g::RAGDOLL_BLOCKED != 0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HealthValues {
    pub base_max: f32,
    pub max: f32,
    pub current: f32,
}

pub unsafe fn health_values(ped: usize) -> Option<HealthValues> {
    let hc = game_fn!(g::HEALTH_COMPONENT, fn(u32) -> usize)(entity_id(ped));
    if hc == 0 {
        return None;
    }
    let obj = rd::<usize>(hc + g::HEALTH_OBJECT);
    if !plausible(obj) {
        return None;
    }
    let attr = rd::<usize>(obj + g::HEALTH_ATTRIBUTE);
    if !plausible(attr) {
        return None;
    }
    Some(HealthValues {
        base_max: rd(attr + g::HEALTH_BASE_MAX),
        max: rd(attr + g::HEALTH_MAX),
        current: rd(attr + g::HEALTH_CURRENT),
    })
}

pub unsafe fn set_base_max_health(ped: usize, base: f32) {
    game_fn!(g::PED_SET_BASE_MAX_HEALTH, fn(usize, f32))(ped, base);
}

pub unsafe fn combat_attributes(ped: usize) -> Option<[u32; g::COMBAT_ATTRIBUTE_WORDS]> {
    let comp = game_fn!(g::PED_COMPONENT_15, fn(usize) -> usize)(ped);
    if comp == 0 {
        return None;
    }
    Some(rd(comp + g::PED_COMP15_COMBAT_ATTRIBUTES))
}

pub unsafe fn vehicle_tint(veh: usize) -> Option<[f32; 3]> {
    let drawable = rd::<usize>(veh + g::ENTITY_DRAWABLE);
    if !plausible(drawable) {
        return None;
    }
    let params = game_fn!(g::ENTITY_SHADER_PARAMS, fn(usize) -> usize)(drawable);
    if !plausible(params) {
        return None;
    }
    Some(rd(params + g::VEHICLE_TINT))
}

pub unsafe fn vehicle_parts(veh: usize) -> Vec<u32> {
    let comp = game_fn!(g::VEHICLE_PARTS_COMPONENT, fn(u32) -> usize)(entity_id(veh));
    if !plausible(comp) {
        return Vec::new();
    }
    let n = rd::<u32>(comp + g::PARTS_COUNT);
    let list = rd::<usize>(comp + g::PARTS_LIST);
    if n == 0 || n > g::PARTS_MAX || !plausible(list) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..n as usize {
        let def = rd::<usize>(list + g::PART_ENTRY_SIZE * i + g::PART_ENTRY_DEF);
        if plausible(def) {
            out.push(rd::<u32>(def + g::PART_DEF_HASH));
        }
    }
    out
}

pub unsafe fn has_vehicle_appearance(veh: usize) -> bool {
    plausible(game_fn!(g::VEHICLE_APPEARANCE_COMPONENT, fn(u32) -> usize)(entity_id(veh)))
}

pub unsafe fn vehicle_custom_items(veh: usize) -> Vec<(u32, u32)> {
    let comp = game_fn!(g::VEHICLE_APPEARANCE_COMPONENT, fn(u32) -> usize)(entity_id(veh));
    if !plausible(comp) {
        return Vec::new();
    }
    let n = rd::<u32>(comp + g::APPEARANCE_ALLOWED_COUNT);
    let list = rd::<usize>(comp + g::APPEARANCE_ALLOWED_LIST);
    if n == 0 || n > g::APPEARANCE_ITEMS_MAX || !plausible(list) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..n as usize {
        let def = rd::<usize>(list + 8 * i);
        if plausible(def) && rd::<u8>(def + g::APPEARANCE_ITEM_DEF_USABLE) == 1 {
            out.push((
                rd::<u32>(def + g::APPEARANCE_ITEM_DEF_HASH),
                rd::<u32>(def + g::APPEARANCE_ITEM_DEF_SLOT),
            ));
        }
    }
    out
}

pub unsafe fn vehicle_installed_custom_items(veh: usize) -> Vec<u32> {
    let comp = game_fn!(g::VEHICLE_APPEARANCE_COMPONENT, fn(u32) -> usize)(entity_id(veh));
    if !plausible(comp) {
        return Vec::new();
    }
    let container = rd::<usize>(comp + g::APPEARANCE_INSTALLED);
    if !plausible(container) {
        return Vec::new();
    }
    let n = rd::<u32>(container + g::APPEARANCE_INSTALLED_COUNT);
    if n == 0 || n > g::APPEARANCE_INSTALLED_MAX {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..n as usize {
        let def = rd::<usize>(container + g::APPEARANCE_INSTALLED_LIST + 8 * i);
        if plausible(def) {
            out.push(rd::<u32>(def + g::APPEARANCE_ITEM_DEF_HASH));
        }
    }
    out
}

pub unsafe fn damage_multipliers(ped: usize) -> Option<[f32; g::damage::TYPES]> {
    let comp = game_fn!(g::PED_COMPONENT_32, fn(u32) -> usize)(entity_id(ped));
    if comp == 0 {
        return None;
    }
    let block = rd::<usize>(comp + g::damage::MULTIPLIERS);
    if block == 0 {
        return None;
    }
    let mut out = [1.0; g::damage::TYPES];
    for (t, v) in out.iter_mut().enumerate() {
        *v = rd::<f32>(block + g::damage::FIRST + g::damage::STRIDE * t);
    }
    Some(out)
}

pub unsafe fn set_damage_multipliers(ped: usize, values: &[f32; g::damage::TYPES]) {
    let set = game_fn!(g::PED_SET_DAMAGE_MULTIPLIER, fn(usize, i32, f32));
    for (t, &v) in values.iter().enumerate() {
        set(ped, t as i32, v);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleModelEntry {
    pub hash: u64,
    pub name_label: u32,
    pub make_label: u32,
}

pub fn vehicle_models() -> Vec<VehicleModelEntry> {
    Pool::VehicleModels
        .live()
        .into_iter()
        .filter_map(|mi| unsafe {
            if rd::<u8>(mi + archetype::MODEL_TYPE) & archetype::MODEL_TYPE_MASK != archetype::TYPE_VEHICLE {
                return None;
            }
            Some(VehicleModelEntry {
                hash: rd::<u64>(mi + archetype::MODEL_HASH),
                name_label: rd::<u32>(mi + g::vehicle_model::NAME_LABEL),
                make_label: rd::<u32>(mi + g::vehicle_model::MAKE_LABEL),
            })
        })
        .collect()
}

pub fn text(label: u32) -> Option<alloc::string::String> {
    const MAX: usize = 512;
    let p = game_fn!(g::TEXT_GET_STRING, fn(u32, u8) -> *const u8)(label, 1);
    if p.is_null() {
        return None;
    }
    let bytes = unsafe {
        let mut n = 0;
        while n < MAX && *p.add(n) != 0 {
            n += 1;
        }
        core::slice::from_raw_parts(p, n)
    };
    (!bytes.is_empty()).then(|| alloc::string::String::from_utf8_lossy(bytes).into_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: u32,
    pub kind: u8,
}

pub fn lookup_model(hash: u64) -> Option<ModelInfo> {
    let f = game_fn!(g::GET_ARCHETYPE_FROM_HASH, fn(u64, *mut u32, u8) -> usize);
    let mut id = archetype::INVALID_MODEL_ID;
    let arch = f(hash, &mut id, 0);
    if arch == 0 || id & archetype::INVALID_MODEL_ID == archetype::INVALID_MODEL_ID {
        return None;
    }
    let kind = unsafe { rd::<u8>(arch + archetype::MODEL_TYPE) } & archetype::MODEL_TYPE_MASK;
    Some(ModelInfo { id, kind })
}

pub fn all_models() -> Vec<(u64, u8)> {
    use g::archetype_map as am;
    let mut out = Vec::new();
    unsafe {
        let map = game_addr(g::ARCHETYPE_MAP);
        let buckets = rd::<u32>(map + am::BUCKETS) as usize;
        if buckets == 0 || buckets > 1 << 20 {
            return out;
        }
        for b in 0..buckets {
            let bucket = map + am::FIRST + am::BUCKET_SIZE * b;
            let n = rd::<u32>(bucket + am::KEY_COUNT) as usize;
            let keys = rd::<usize>(bucket + am::KEYS);
            if n == 0 || n > 1 << 16 || !plausible(keys) {
                continue;
            }
            for k in 0..n {
                let hash = rd::<u64>(keys + 8 * k);
                if let Some(info) = lookup_model(hash) {
                    out.push((hash, info.kind));
                }
            }
        }
    }
    out
}

pub fn model_loaded(id: u32) -> bool {
    game_fn!(g::HAS_MODEL_LOADED, fn(u32) -> u8)(id) != 0
}

pub fn request_model(id: u32) -> u16 {
    #[repr(C, align(16))]
    struct Zero16([u8; 16]);
    let f = game_fn!(g::MODEL_REQUEST, fn(*mut u16, *const u32, usize, *const u32, u8, u8, u8, *const Zero16));
    let mut word = 0u16;
    let zero = 0u32;
    let extra = Zero16([0; 16]);
    f(&mut word, &id, game_addr(g::MODEL_REQUEST_DEFAULTS), &zero, g::model_request::FLAGS_SCRIPT, 1, 0, &extra);
    word
}

pub fn model_request_loaded(word: u16) -> bool {
    if word & g::model_request::INDEX_MASK == 0 {
        return false;
    }
    let w = word;
    game_fn!(g::MODEL_REQUEST_LOADED, fn(*const u16) -> u8)(&w) != 0
}

pub fn release_model_request(word: u16) {
    let mut w = word;
    game_fn!(g::MODEL_REQUEST_RELEASE, fn(*mut u16))(&mut w);
}

pub fn set_streaming_focus(at: Vec3, velocity: Vec3) {
    let p = Float4([at.x, at.y, at.z, 0.0]);
    let v = Float4([velocity.x, velocity.y, velocity.z, 0.0]);
    game_fn!(g::FOCUS_SET_POS, fn(*const Float4, *const Float4))(&p, &v);
}

pub fn streaming_focus_state() -> [u8; g::FOCUS_STATE_SIZE] {
    unsafe { rd(game_addr(g::FOCUS_STATE)) }
}

pub fn restore_streaming_focus(state: [u8; g::FOCUS_STATE_SIZE]) {
    unsafe { wr(game_addr(g::FOCUS_STATE), state) }
}

pub fn clear_streaming_focus() {
    game_fn!(g::FOCUS_CLEAR, fn())();
}

pub fn request_collision_at(at: Vec3) {
    let p = Float4([at.x, at.y, at.z, 0.0]);
    game_fn!(g::COLLISION_REQUEST_AT, fn(*const Float4))(&p);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetStore {
    AnimDicts,
    ParticleAssets,
    TextureDicts,
}

impl AssetStore {
    fn addr(self) -> usize {
        game_addr(match self {
            AssetStore::AnimDicts => g::CLIP_STORE,
            AssetStore::ParticleAssets => g::PTFX_ASSET_STORE,
            AssetStore::TextureDicts => g::TXD_STORE,
        })
    }

    fn wide(self) -> bool {
        self == AssetStore::TextureDicts
    }

    fn entry(self) -> (usize, usize, usize) {
        use g::asset_store as s;
        if self.wide() {
            (s::WIDE_ENTRY_SIZE, 8, 12)
        } else {
            (s::ENTRY_SIZE, 4, 8)
        }
    }

    fn key(self, hash: u64) -> u64 {
        if self == AssetStore::AnimDicts && hash != 0 {
            let mut out = hash as u32;
            game_fn!(g::CLIP_DICT_ALIAS, fn(*mut u32, u32))(&mut out, hash as u32);
            out as u64
        } else if self.wide() {
            hash
        } else {
            hash & 0xFFFF_FFFF
        }
    }

    unsafe fn entry_key(self, e: usize) -> u64 {
        if self.wide() {
            rd::<u64>(e)
        } else {
            rd::<u32>(e) as u64
        }
    }

    fn map(self) -> Option<(usize, u32, usize)> {
        use g::asset_store as s;
        let store = self.addr();
        unsafe {
            let buckets = rd::<usize>(store + s::BUCKETS);
            let n = rd::<u32>(store + s::BUCKET_COUNT);
            let entries = rd::<usize>(store + s::ENTRIES);
            (n != 0 && n <= 1 << 20 && plausible(buckets) && plausible(entries)).then_some((buckets, n, entries))
        }
    }

    pub fn object(self, hash: u64) -> Option<u32> {
        use g::asset_store as s;
        let key = self.key(hash);
        let (buckets, n, entries) = self.map()?;
        if key == 0 {
            return None;
        }
        let (size, slot_at, next_at) = self.entry();
        unsafe {
            let mut i = rd::<u32>(buckets + 4 * (key % n as u64) as usize);
            for _ in 0..4096 {
                if i == u32::MAX {
                    return None;
                }
                let e = entries + size * i as usize;
                if self.entry_key(e) == key {
                    let slot = rd::<u32>(e + slot_at);
                    if slot == u32::MAX || slot & s::SLOT_MASK == s::SLOT_MASK {
                        return None;
                    }
                    return Some(rd::<u32>(self.addr() + s::BASE).wrapping_add(slot & s::SLOT_MASK));
                }
                i = rd::<u32>(e + next_at);
            }
            None
        }
    }

    pub fn names(self) -> Vec<u64> {
        let mut out = Vec::new();
        let Some((buckets, n, entries)) = self.map() else { return out };
        let (size, _, next_at) = self.entry();
        unsafe {
            for b in 0..n as usize {
                let mut i = rd::<u32>(buckets + 4 * b);
                for _ in 0..4096 {
                    if i == u32::MAX {
                        break;
                    }
                    let e = entries + size * i as usize;
                    out.push(self.entry_key(e));
                    i = rd::<u32>(e + next_at);
                }
            }
        }
        out
    }
}

pub fn request_streaming_object(object: u32) {
    game_fn!(g::STREAMING_REQUEST, fn(u32, u16, u32))(object, g::STREAMING_PRIORITY_SCRIPT, g::STREAMING_FLAG_SCRIPT);
    game_fn!(g::STREAMING_SET_FLAGS, fn(u32, u32))(object, g::STREAMING_FLAG_SCRIPT);
}

pub fn streaming_object_loaded(object: u32) -> bool {
    let o = object;
    game_fn!(g::STREAMING_HAS_LOADED, fn(*const u32) -> u8)(&o) != 0
}

pub fn release_streaming_object(object: u32) {
    game_fn!(g::STREAMING_CLEAR_FLAGS, fn(u32, u32))(object, g::STREAMING_FLAG_SCRIPT);
}

pub fn create_ped(model_id: u32, at: Vec3, heading: f32) -> usize {
    use g::ped_params as pp;
    let init = game_fn!(g::PED_PARAMS_INIT, fn(*mut u8, *const u32, *const [f32; 16]));
    let create = game_fn!(g::CREATE_PED_FROM_PARAMS, fn(*mut u8) -> usize);
    let post = game_fn!(g::PED_POST_CREATE, fn(usize, i32, u8));
    let release_ref = game_fn!(g::STREAMING_REF_RELEASE, fn(usize, usize));
    #[repr(C, align(32))]
    struct Mtx([f32; 16]);
    let [r, f, u] = math::basis(heading);
    let m = Mtx([r.x, r.y, r.z, 0.0, f.x, f.y, f.z, 0.0, u.x, u.y, u.z, 0.0, at.x, at.y, at.z, 0.0]);
    let mut params = Block::<{ pp::SIZE }>::new();
    let id = model_id;
    init(params.ptr(), &id, &m.0);
    params.put(pp::KIND, pp::KIND_VALUE);
    params.put(pp::SOURCE, pp::SOURCE_VALUE);
    params.put(pp::ENTITY_TYPE, pp::ENTITY_TYPE_VALUE);
    params.put(pp::FLAG_60, 0u8);
    params.put(pp::FLAG_64, 1u8);
    params.put(pp::FLAG_69, 1u8);
    let ped = create(params.ptr());
    if ped != 0 {
        post(ped, 0, 0);
    }
    unsafe {
        let base = params.ptr() as usize;
        let r = rd::<usize>(base + pp::REF);
        if r != 0 {
            release_ref(r, base + pp::REF);
        }
        wr::<usize>(base + pp::REF, 0);
        let obj = rd::<usize>(base + pp::RELEASE_OBJ);
        if plausible(obj) {
            let vt = rd::<usize>(obj);
            let rel: extern "C" fn(usize) = core::mem::transmute(rd::<usize>(vt + pp::RELEASE_OBJ_VT_SLOT));
            rel(obj);
        }
    }
    ped
}

pub fn create_object(model_hash: u64, at: Vec3, heading: f32) -> usize {
    #[repr(C, align(32))]
    struct Mtx([[f32; 4]; 4]);
    let [r, f, u] = math::basis(heading);
    let m = Mtx([[r.x, r.y, r.z, 0.0], [f.x, f.y, f.z, 0.0], [u.x, u.y, u.z, 0.0], [at.x, at.y, at.z, 0.0]]);
    let owner = unsafe { rd::<u32>(game_addr(g::SCRIPT_OWNER_DEFAULT)) };
    game_fn!(g::OBJECT_CREATE_AT, fn(u64, *const Mtx, u32, u32) -> usize)(model_hash, &m, 1, owner)
}

pub fn object_model_in_use(model_hash: u64) -> Option<usize> {
    Pool::Objects.live().into_iter().find(|&o| {
        unsafe { model_of(o) == model_hash && rd::<usize>(o + g::ENTITY_DRAWABLE) != 0 }
    })
}

pub unsafe fn delete_object(obj: usize) {
    game_fn!(g::OBJECT_DESTROY, fn(usize))(obj);
}

pub unsafe fn delete_ped(ped: usize) {
    game_fn!(g::PED_DELETE, fn(usize, u8))(ped, 0);
}

#[repr(C, align(32))]
pub struct VehicleParams([u8; vp::SIZE]);

impl VehicleParams {
    fn addr(&mut self) -> usize {
        self.0.as_mut_ptr() as usize
    }

    pub fn cleanup(mut self: Box<Self>) {
        let p = self.addr();
        let sub_dtor = game_fn!(g::VEH_PARAMS_SUB_DTOR, fn(usize));
        let release = game_fn!(g::VEH_PARAMS_RELEASE, fn(usize));
        let free = game_fn!(g::GAME_FREE, fn(usize));
        unsafe {
            let q = p + vp::SUB_OBJECT;
            wr::<u64>(q + vp::SUB_OBJECT_TAG, vp::SUB_OBJECT_TAG_VALUE);
            sub_dtor(q);
            wr::<u64>(p + vp::BUFFER_A_TAG, vp::BUFFER_A_TAG_VALUE);
            wr::<u32>(p + vp::BUFFER_A_LEN, 0);
            let a = rd::<usize>(p + vp::BUFFER_A);
            if a != 0 {
                free(a);
            }
            wr::<u32>(p + vp::BUFFER_A_CAP, 0);
            wr::<u64>(p + vp::BUFFER_A, 0);
            release(rd::<usize>(p + vp::RESOURCE));
            wr::<u32>(p + vp::BUFFER_B_LEN, 0);
            let b = rd::<usize>(p + vp::BUFFER_B);
            if b != 0 {
                free(b);
            }
        }
    }
}

pub fn create_vehicle(model_id: u32, at: Vec3, heading: f32) -> Option<(usize, Option<Box<VehicleParams>>)> {
    let ctor = game_fn!(g::VEH_PARAMS_CTOR, fn(usize));
    let create = game_fn!(g::CREATE_VEHICLE_FROM_PARAMS, fn(usize) -> usize);
    let register = game_fn!(g::WORLD_REGISTER_NEW_ENTITY, fn(usize, usize, usize, i32) -> u8);
    let mut params = Box::new(VehicleParams([0; vp::SIZE]));
    let p = params.addr();
    ctor(p);
    let [r, f, u] = math::basis(heading);
    unsafe {
        for &(off, v) in vp::DEFAULTS {
            match v {
                vp::Value::U8(x) => wr(p + off, x),
                vp::Value::U16(x) => wr(p + off, x),
                vp::Value::U32(x) => wr(p + off, x),
                vp::Value::F32(x) => wr(p + off, x),
            }
        }
        wr::<u32>(p + vp::MODEL_ID, model_id);
        wr::<u64>(p + vp::KIND, vp::KIND_VALUE);
        wr::<u16>(p + vp::ENTITY_TYPE, vp::ENTITY_TYPE_VALUE);
        for (i, row) in [r, f, u, at].into_iter().enumerate() {
            wr::<[f32; 4]>(p + vp::MATRIX + 16 * i, [row.x, row.y, row.z, 0.0]);
        }
        let counter = game_addr(g::VEHICLE_COUNTER);
        let c = rd::<u32>(counter).wrapping_add(1);
        wr::<u32>(counter, c);
        wr::<u32>(p + vp::COUNTER, c);
        wr::<u8>(p + vp::HAS_VARIATION, 0);
    }
    let veh = create(p);
    if veh == 0 {
        params.cleanup();
        return None;
    }
    let world = unsafe { rd::<usize>(game_addr(g::WORLD_ENTITY_MANAGER)) };
    if world != 0 && register(world, veh, p, -1) != 0 {
        Some((veh, Some(params)))
    } else {
        params.cleanup();
        Some((veh, None))
    }
}

pub unsafe fn add_entity_to_world_and_wake(ent: usize) -> bool {
    if rd::<usize>(ent + entity::PHYSICS_INST) == 0 {
        return false;
    }
    let loc = rd::<u32>(game_addr(g::WORLD_DEFAULT_LOCATION));
    game_fn!(g::WORLD_ADD, fn(usize, u32, u8, u8) -> u64)(ent, loc, 0, 0);
    game_fn!(g::PHYS_WAKE, fn(usize, usize))(ent, game_addr(g::PHYSICS_WORLD));
    true
}

pub unsafe fn ped_vehicle(ped: usize) -> Option<usize> {
    let id = entity_id(ped);
    let info_comp = game_fn!(g::PED_COMPONENT_51, fn(u32) -> usize);
    let veh_of = game_fn!(g::VEHICLE_FROM_ID, fn(u32) -> usize);
    let c = info_comp(id);
    if c != 0 {
        let info = rd::<usize>(c + g::PED_VEHICLE_INFO);
        if info != 0 && rd::<u8>(info + g::VEHICLE_INFO_FLAGS) & g::VEHICLE_INFO_IN_VEHICLE != 0 {
            let v = veh_of(rd::<u32>(info + g::VEHICLE_INFO_VEHICLE_ID));
            if v != 0 {
                return Some(v);
            }
        }
    }
    let vc = game_fn!(g::PED_COMPONENT_71, fn(u32) -> usize)(id);
    if vc != 0 && rd::<u32>(vc + g::PED_VEHCOMP_FLAGS) & g::PED_VEHCOMP_IN_VEHICLE != 0 {
        let v = rd::<usize>(vc + g::PED_VEHCOMP_VEHICLE) & !0xF;
        if v != 0 && Pool::Vehicles.slot_of(v).is_some() {
            return Some(v);
        }
    }
    None
}

pub unsafe fn ped_state_blocks(ped: usize) -> [(&'static str, usize, usize); 4] {
    let id = entity_id(ped);
    let info_comp = game_fn!(g::PED_COMPONENT_51, fn(u32) -> usize)(id);
    let info = if info_comp != 0 { rd::<usize>(info_comp + g::PED_VEHICLE_INFO) } else { 0 };
    let veh_comp = game_fn!(g::PED_COMPONENT_71, fn(u32) -> usize)(id);
    [
        ("ped", ped, 0x1000),
        ("comp51", info_comp, g::PED_VEHICLE_INFO + 8),
        ("vehinfo", info, 0x100),
        ("comp71", veh_comp, g::PED_VEHCOMP_VEHICLE + 8),
    ]
}

pub unsafe fn seat_ped(ped: usize, veh: usize, seat: u32) -> bool {
    game_fn!(g::PED_INTO_VEHICLE, fn(usize, usize, u8, u32))(ped, veh, 0, seat);
    ped_vehicle(ped) == Some(veh)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponEntry {
    pub hash: u32,
    pub name_label: u32,
    pub group: u32,
}

pub fn weapon_items() -> Vec<WeaponEntry> {
    unsafe {
        let registry = rd::<usize>(game_addr(g::ITEMDEF_REGISTRY));
        if registry == 0 {
            return Vec::new();
        }
        let entries = rd::<usize>(registry + g::ITEMDEF_ENTRIES);
        let count = rd::<u16>(registry + g::ITEMDEF_COUNT) as usize;
        if entries == 0 {
            return Vec::new();
        }
        let find = game_fn!(g::WEAPON_INFO_FIND, fn(u32) -> usize);
        let label = game_fn!(g::ITEMDEF_NAME_LABEL, fn(u32, *mut u32, u8) -> bool);
        let mut out = Vec::new();
        for i in 0..count {
            let rec = entries + g::ITEMDEF_ENTRY_SIZE * i + g::ITEMDEF_ENTRY_REC;
            if rd::<u32>(rec + g::ITEMDEF_REC_TYPE) != g::ITEM_TYPE_WEAPON {
                continue;
            }
            let hash = rd::<u32>(rec + g::ITEMDEF_REC_HASH);
            if g::HIDDEN_WEAPONS.contains(&hash) {
                continue;
            }
            let info = find(hash);
            if info == 0 {
                continue;
            }
            let data = rd::<usize>(info + g::WEAPON_INFO_DATA);
            let group = if data == 0 { 0 } else { rd::<u32>(data + g::WEAPON_DATA_GROUP) };
            let mut name_label = hash;
            label(hash, &mut name_label, 0);
            out.push(WeaponEntry { hash, name_label, group });
        }
        out
    }
}

pub unsafe fn can_take_weapon(ped: usize, hash: u32) -> bool {
    let inv = inventory(ped);
    let info = game_fn!(g::WEAPON_INFO_FIND, fn(u32) -> usize)(hash);
    inv != 0 && info != 0 && game_fn!(g::INV_CAN_ADD_WEAPON, fn(usize, usize, u8) -> bool)(inv + inv::QUERY, info, 0)
}

pub const CARRY_LIFT: i32 = 0x100;

const CARRY_FIELDS: [usize; 7] = [
    inv::CARRY_LIMITS[0],
    inv::CARRY_LIMITS[1],
    inv::CARRY_LIMITS[2],
    inv::CARRY_DEFAULTS[0],
    inv::CARRY_DEFAULTS[1],
    inv::CARRY_MAXIMA[0],
    inv::CARRY_MAXIMA[1],
];

pub const fn carry_unlifted(v: i32) -> Option<i32> {
    match v {
        0..CARRY_LIFT => Some(v),
        CARRY_LIFT..0x200 => Some(v - CARRY_LIFT),
        _ => None,
    }
}

pub unsafe fn carry_limits_lifted(ped: usize) -> Option<bool> {
    let inventory = inventory(ped);
    if !plausible(inventory) {
        return None;
    }
    let q = inventory + inv::QUERY;
    Some(inv::CARRY_LIMITS.iter().any(|&f| rd::<i32>(q + f) >= CARRY_LIFT && carry_unlifted(rd(q + f)).is_some()))
}

pub unsafe fn set_carry_limits_lifted(ped: usize, lifted: bool) -> bool {
    let inventory = inventory(ped);
    if !plausible(inventory) {
        return false;
    }
    let q = inventory + inv::QUERY;
    for f in CARRY_FIELDS {
        if let Some(v) = carry_unlifted(rd::<i32>(q + f)) {
            wr(q + f, if lifted { v + CARRY_LIFT } else { v });
        }
    }
    true
}

pub fn show_text(text: &str) -> bool {
    let queue = unsafe { rd::<usize>(game_addr(g::UI_MSG_QUEUE)) };
    if queue == 0 {
        return false;
    }
    let mut s: Vec<u8> = text.bytes().filter(|&b| b != 0).take(250).collect();
    s.push(0);
    game_fn!(g::UI_SHOW_TEXT, fn(usize, *const u8))(queue, s.as_ptr());
    true
}

pub fn weapon_exists(hash: u32) -> bool {
    let registry = unsafe { rd::<usize>(game_addr(g::ITEMDEF_REGISTRY)) };
    if registry == 0 {
        return false;
    }
    let rec = game_fn!(g::ITEMDEF_FIND, fn(usize, u32) -> usize)(registry, hash);
    rec != 0 && unsafe { rd::<u32>(rec + g::ITEMDEF_REC_TYPE) } == g::ITEM_TYPE_WEAPON
}

pub unsafe fn script_handle(ent: usize) -> [u64; 2] {
    let mut h = [0u64; 2];
    game_fn!(g::ENTITY_TO_SCRIPT_HANDLE, fn(usize, *mut [u64; 2], i32))(ent, &mut h, 2);
    h
}

pub unsafe fn inventory(ped: usize) -> usize {
    game_fn!(g::INVENTORY_GET, fn(u32) -> usize)(entity_id(ped))
}

pub unsafe fn find_item(inventory: usize, hash: u32) -> usize {
    let mut found = 0;
    if !for_each_item(inventory, |item, h| {
        if h == hash {
            found = item;
            false
        } else {
            true
        }
    }) {
        return found;
    }
    let (mut slot, mut mode) = (-1i32, -1i32);
    game_fn!(g::INV_FIND_ITEM_BY_DEF, fn(usize, *const u32, *mut i32, *mut i32) -> usize)(
        inventory + inv::QUERY,
        &hash,
        &mut slot,
        &mut mode,
    )
}

pub unsafe fn find_items(inventory: usize, hash: u32) -> Vec<usize> {
    let mut out = Vec::new();
    if !for_each_item(inventory, |item, h| {
        if h == hash {
            out.push(item);
        }
        true
    }) {
        let one = find_item(inventory, hash);
        if one != 0 {
            out.push(one);
        }
    }
    out
}

unsafe fn for_each_item(inventory: usize, mut f: impl FnMut(usize, u32) -> bool) -> bool {
    let c = rd::<usize>(inventory + inv::CONTAINER);
    if !plausible(c) {
        return false;
    }
    let n = rd::<u32>(c + inv::MAP_GROUP_COUNT) as usize;
    let groups = rd::<usize>(c + inv::MAP_GROUPS);
    if !(1..=4096).contains(&n) || !plausible(groups) {
        return false;
    }
    for gi in 0..n {
        let grp = groups + gi * inv::MAP_GROUP_SIZE;
        for j in 0..16 {
            if rd::<u8>(grp + j) >= 0x80 {
                continue;
            }
            let item = rd::<usize>(grp + 16 + j * 24 + 16);
            if !plausible(item) {
                continue;
            }
            let def = rd::<usize>(item + inv::ITEM_DEF);
            if plausible(def) && !f(item, rd::<u32>(def + inv::DEF_HASH)) {
                return true;
            }
        }
    }
    true
}

pub unsafe fn add_weapon_item(inventory: usize, hash: u32, ammo: u32) -> bool {
    let add = game_fn!(g::INV_ADD_WEAPON, fn(usize, *mut u32, *const u8, *const u8));
    let mut req = Block::<{ inv::GIVE_REQ_SIZE }>::new();
    req.put(inv::GIVE_WEAPON_HASH, hash);
    req.put(inv::GIVE_REASON, inv::REASON_PICKUP);
    req.put(inv::GIVE_AMMO, ammo.min(i32::MAX as u32) as i32);
    req.put(inv::GIVE_SLOT_HINT, inv::SLOT_NONE);
    let mut cb = Block::<{ inv::CALLBACK_SIZE }>::new();
    let mut txn = 0u32;
    add(inventory + inv::QUERY, &mut txn, req.ptr(), cb.ptr());
    txn != 0
}

pub unsafe fn add_items(inventory: usize, hash: u32, count: u32, reason: u32) -> bool {
    let obj = rd::<usize>(inventory + inv::TXN_OBJECT);
    if !plausible(obj) || count == 0 {
        return false;
    }
    let (mut id, flags) = (0u32, 0u8);
    game_fn!(g::INV_ADD_ITEMS, fn(usize, *mut u32, u32, i64, u32, *const u8))(obj, &mut id, hash, count as i64, reason, &flags);
    true
}

pub unsafe fn remove_item(inventory: usize, item: usize, reason: u32) -> bool {
    let obj = rd::<usize>(inventory + inv::TXN_OBJECT);
    let def = rd::<usize>(item + inv::ITEM_DEF);
    if !plausible(obj) || !plausible(def) {
        return false;
    }
    let mut txn = game_fn!(g::INV_BEGIN_TXN, fn(usize, u32, u8) -> usize)(obj, reason, 0);
    if txn == 0 {
        return false;
    }
    let mut op = Block::<{ inv::REMOVE_OP_SIZE }>::new();
    op.put(inv::REMOVE_OP_REASON, reason);
    op.put(inv::REMOVE_OP_KEY, rd::<[u64; 2]>(item + inv::ITEM_KEY));
    op.put(inv::REMOVE_OP_COUNT, 1i64);
    op.put(inv::REMOVE_OP_HASH, rd::<u32>(def + inv::DEF_HASH));
    game_fn!(g::INV_TXN_REMOVE, fn(usize, *mut u8, u8) -> bool)(txn, op.ptr(), 0);
    let mut id = 0u32;
    game_fn!(g::INV_SUBMIT_TXN, fn(usize, *mut u32, *mut usize))(obj, &mut id, &mut txn);
    txn != 0
}

pub unsafe fn item_count(inventory: usize, hash: u32) -> u32 {
    game_fn!(g::INV_ITEM_COUNT, fn(usize, u32) -> i32)(inventory + inv::QUERY, hash).max(0) as u32
}

pub unsafe fn give_items(inventory: usize, hash: u32, count: u32) -> bool {
    let query2 = rd::<usize>(inventory + inv::QUERY + 8);
    if count == 0 || !plausible(query2) {
        return false;
    }
    let none = rd::<u32>(game_addr(g::INV_TXN_NONE));
    let mut txn = none;
    let flag = 0u8;
    game_fn!(g::INV_ADD_ITEMS_CHECKED, fn(usize, *mut u32, u32, i64, u32, *const u8))(query2, &mut txn, hash, count as i64, g::ITEM_ADD_REASON, &flag);
    txn != none
}

pub unsafe fn take_items(inventory: usize, hash: u32, count: u32) -> bool {
    if count == 0 {
        return false;
    }
    let none = rd::<u32>(game_addr(g::INV_TXN_NONE));
    let mut txn = none;
    game_fn!(g::INV_REMOVE_ITEMS, fn(usize, *mut u32, u32, i64, u32, i32))(
        inventory + inv::QUERY,
        &mut txn,
        hash,
        count as i64,
        g::ITEM_REMOVE_REASON,
        0,
    );
    txn != none
}

pub unsafe fn item_hashes(inventory: usize) -> Vec<u32> {
    let mut out = Vec::new();
    let c = rd::<usize>(inventory + inv::CONTAINER);
    if !plausible(c) {
        return out;
    }
    let n = rd::<u32>(c + inv::MAP_GROUP_COUNT) as usize;
    let groups = rd::<usize>(c + inv::MAP_GROUPS);
    if !(1..=4096).contains(&n) || !plausible(groups) {
        return out;
    }
    for gi in 0..n {
        let grp = groups + gi * inv::MAP_GROUP_SIZE;
        for j in 0..16 {
            if rd::<u8>(grp + j) >= 0x80 {
                continue;
            }
            let item = rd::<usize>(grp + 16 + j * 24 + 16);
            if !plausible(item) {
                continue;
            }
            let def = rd::<usize>(item + inv::ITEM_DEF);
            if plausible(def) {
                let h = rd::<u32>(def + inv::DEF_HASH);
                if h != 0 && !out.contains(&h) {
                    out.push(h);
                }
            }
        }
    }
    out
}

pub fn item_def(hash: u32) -> Option<(u32, u32)> {
    unsafe {
        let registry = rd::<usize>(game_addr(g::ITEMDEF_REGISTRY));
        if registry == 0 {
            return None;
        }
        let rec = game_fn!(g::ITEMDEF_FIND, fn(usize, u32) -> usize)(registry, hash);
        if rec == 0 {
            return None;
        }
        let mut label = hash;
        game_fn!(g::ITEMDEF_NAME_LABEL, fn(u32, *mut u32, u8) -> bool)(hash, &mut label, 0);
        Some((rd::<u32>(rec + g::ITEMDEF_REC_TYPE), label))
    }
}

unsafe fn weapon_manager(ped: usize) -> usize {
    game_fn!(g::PED_WEAPON_MGR_COMPONENT, fn(u32) -> usize)(entity_id(ped))
}

pub unsafe fn weapons_enabled(ped: usize) -> Option<bool> {
    let wm = weapon_manager(ped);
    (wm != 0).then(|| rd::<u8>(wm + g::WEAPON_MGR_ENABLED) & g::WEAPON_MGR_ENABLED_BIT != 0)
}

pub unsafe fn enable_weapons(ped: usize) {
    let h = script_handle(ped);
    if h[0] != 0 {
        game_fn!(g::PED_SET_WEAPONS_ENABLED, fn(*const [u64; 2], u64))(&h, 1);
    }
}

pub unsafe fn draw_item(ped: usize, item: usize) -> bool {
    let id = entity_id(ped);
    let equip = game_fn!(g::EQUIP_COMPONENT, fn(u32) -> usize)(id);
    let wm = weapon_manager(ped);
    let key = (item + inv::ITEM_KEY) as *const u8;
    if equip != 0 && wm != 0 {
        let mut req = Block::<{ inv::EQUIP_REQ_SIZE }>::new();
        req.put(
            0,
            if rd::<u8>(wm + g::WEAPON_MGR_EQUIP_MODE) & 0x10 != 0 {
                1u32
            } else {
                2u32
            },
        );
        req.put(4, 3u32);
        req.put(0x0D, 1u8);
        req.put(0x0E, 1u8);
        if game_fn!(g::EQUIP_REQUEST, fn(usize, *const u8, u32, *mut u8) -> u8)(equip + inv::EQUIP_TARGET, key, 0, req.ptr()) != 0 {
            return true;
        }
    }
    let (k0, k1) = (rd::<u64>(item + inv::ITEM_KEY), rd::<u64>(item + inv::ITEM_KEY + 8));
    let key4: [u32; 4] = [(k0 >> 32) as u32, k0 as u32, (k1 >> 32) as u32, k1 as u32];
    game_fn!(g::EQUIP_INVENTORY_WEAPON, fn(usize, *const u32, i32, i32, u8, u8, i32))(ped, key4.as_ptr(), 0, 0, 0, 1, 0);
    false
}

pub unsafe fn held_weapon(ped: usize) -> u32 {
    let wm = weapon_manager(ped);
    if wm == 0 {
        return 0;
    }
    let get = game_fn!(g::EQUIP_SLOTS_GET_WEAPON_HASH, fn(usize, u32) -> u32);
    let slots = wm + g::WEAPON_MGR_EQUIP_SLOTS;
    let (a, b) = (get(slots, 0), get(slots, 1));
    if a != b {
        a ^ b
    } else {
        a
    }
}

pub unsafe fn wanted_component(ped: usize) -> usize {
    game_fn!(g::WANTED_COMPONENT, fn(u32) -> usize)(entity_id(ped))
}

pub unsafe fn wanted_level(ped: usize) -> u32 {
    let w = wanted_component(ped);
    if w == 0 {
        0
    } else {
        rd::<i32>(w + g::WANTED_CURRENT_LEVEL).clamp(0, g::WANTED_MAX_LEVEL as i32) as u32
    }
}

pub unsafe fn clear_wanted_level(ped: usize) {
    game_fn!(g::WANTED_CLEAR_FOR_PLAYER, fn(usize))(ped);
}

pub unsafe fn set_wanted_level(ped: usize, level: u32) {
    let level = level.min(g::WANTED_MAX_LEVEL) as i32;
    game_fn!(g::WANTED_SET_LEVEL, fn(usize, i32, u8, u8, u8))(ped, level, 1, 1, 1);
}

pub fn max_wanted_level() -> u32 {
    let v = unsafe { core::ptr::read_volatile(game_addr(g::WANTED_MAX_LEVEL_GLOBAL) as *const i32) };
    v.clamp(0, g::WANTED_MAX_LEVEL as i32) as u32
}

pub fn set_max_wanted_level(max: u32) {
    game_fn!(g::WANTED_SET_MAX_LEVEL, fn(i32))(max.min(g::WANTED_MAX_LEVEL) as i32);
}

pub unsafe fn ignored_by_police(ped: usize) -> Option<bool> {
    let w = wanted_component(ped);
    (w != 0).then(|| rd::<u32>(w + g::WANTED_FLAGS) & g::WANTED_IGNORE_CRIMES != 0)
}

pub unsafe fn set_ignored_by_police(ped: usize, ignored: bool) -> bool {
    let w = wanted_component(ped);
    if w == 0 {
        return false;
    }
    let f = rd::<u32>(w + g::WANTED_FLAGS);
    wr::<u32>(
        w + g::WANTED_FLAGS,
        if ignored {
            f | g::WANTED_IGNORE_CRIMES
        } else {
            f & !g::WANTED_IGNORE_CRIMES
        },
    );
    true
}

pub fn cheat_spawn_vehicle(model_hash: u64) {
    game_fn!(g::CHEAT_SPAWN_VEHICLE, fn(u64))(model_hash);
}

pub mod files;
pub mod fire;

pub fn relationship_group(hash: u32) -> usize {
    game_fn!(g::RELATIONSHIP_GROUP_FIND, fn(u32) -> usize)(hash)
}

pub fn relationship_groups() -> Vec<u32> {
    use g::relationship_groups as rg;
    let f = game_addr(g::RELATIONSHIP_GROUP_FIND.rva);
    unsafe {
        let count_at = (f + rg::COUNT_NEXT).wrapping_add_signed(rd::<i32>(f + rg::COUNT_DISP) as isize);
        let table_at = (f + rg::TABLE_NEXT).wrapping_add_signed(rd::<i32>(f + rg::TABLE_DISP) as isize);
        let n = rd::<u16>(count_at) as usize;
        let table = rd::<usize>(table_at);
        if n == 0 || n > 4096 || !plausible(table) {
            return Vec::new();
        }
        (0..n).map(|i| rd::<u32>(table + i * rg::ENTRY)).collect()
    }
}

pub mod gameui;

pub unsafe fn outfit_items(h: u32) -> Option<alloc::vec::Vec<[u32; 2]>> {
    use palmetto_layout::game::outfit as o;
    let lock = game_addr(g::OUTFIT_LOCK);
    let enter: extern "C" fn(usize) = core::mem::transmute(game_addr(g::LOCK_ENTER.rva));
    let leave: extern "C" fn(usize) = core::mem::transmute(game_addr(g::LOCK_LEAVE.rva));
    let lookup: extern "C" fn(u32) -> usize = core::mem::transmute(game_addr(g::OUTFIT_LOOKUP.rva));
    enter(lock);
    let e = lookup(h);
    let r = (e != 0).then(|| {
        let n = rd::<u32>(e + o::ITEM_COUNT).min(o::MAX_ITEMS) as usize;
        let p = rd::<usize>(e + o::ITEMS);
        if p == 0 {
            return alloc::vec::Vec::new();
        }
        (0..n).map(|i| [rd::<u32>(p + 8 * i), rd::<u32>(p + 8 * i + 4)]).collect()
    });
    leave(lock);
    r
}

pub unsafe fn outfit_request(h: u32) -> bool {
    let done = [0u64; 4];
    let failed = [0u64; 4];
    let f: extern "C" fn(u32, i32, *const u64, *const u64) -> bool =
        core::mem::transmute(game_addr(g::OUTFIT_REQUEST.rva));
    f(h, g::outfit::OWNER_SCRIPT, done.as_ptr(), failed.as_ptr())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimSceneInfo {
    pub id: u32,
    pub ptr: usize,
    pub name_hash: u32,
    pub kind: u32,
    pub state: u32,
    pub time: f32,
    pub duration: f32,
    pub def_flags: u8,
    pub def_skippable: bool,
    pub script_skippable: bool,
    pub was_skipped: bool,
    pub can_skip: bool,
}

fn read_scenes() -> Vec<AnimSceneInfo> {
    use g::anim_scene as a;
    let mut out = Vec::new();
    unsafe {
        let mgr = rd::<usize>(game_addr(g::ANIM_SCENE_MANAGER));
        if !plausible(mgr) {
            return out;
        }
        let lock = game_addr(g::ANIM_SCENE_MANAGER_LOCK);
        let mut guard = 0usize;
        game_fn!(g::READ_LOCK_ENTER, fn(*mut usize, usize))(&mut guard, lock);
        let groups = rd::<u32>(mgr + a::MGR_GROUP_COUNT) as usize;
        let base = rd::<usize>(mgr + a::MGR_GROUPS);
        if plausible(base) && groups <= 64 {
            for gi in 0..groups {
                let grp = base + a::MGR_GROUP_SIZE * gi;
                for j in 0..16 {
                    if rd::<u8>(grp + j) >= 0x80 {
                        continue;
                    }
                    let e = grp + 16 + 16 * j;
                    let (id, scene) = (rd::<u32>(e), rd::<usize>(e + 8));
                    if !plausible(scene) {
                        continue;
                    }
                    let def = rd::<usize>(scene + a::DEFINITION);
                    let flags = rd::<u8>(scene + a::FLAGS_496);
                    let def_flags = if plausible(def) { rd::<u8>(def + a::DEF_FLAGS) } else { 0 };
                    out.push(AnimSceneInfo {
                        id,
                        ptr: scene,
                        name_hash: rd::<u32>(scene + a::NAME_HASH),
                        kind: rd::<u32>(scene + a::KIND),
                        state: rd::<u32>(scene + a::STATE),
                        time: rd::<f32>(scene + a::TIME),
                        duration: rd::<f32>(scene + a::DURATION),
                        def_flags,
                        def_skippable: def_flags & a::DEF_SKIPPABLE != 0,
                        script_skippable: flags & a::SKIPPABLE_BY_SCRIPT != 0,
                        was_skipped: flags & a::WAS_SKIPPED != 0,
                        can_skip: false,
                    });
                }
            }
        }
        game_fn!(g::READ_LOCK_LEAVE, fn(usize))(lock);
    }
    out
}

pub fn particle_effects() -> Vec<(u16, u32)> {
    use g::ptfx_list as l;
    let mut out = Vec::new();
    unsafe {
        let used = game_addr(g::PTFX_LISTS_USED);
        let disabled = game_addr(g::PTFX_LISTS_DISABLED);
        for i in 0..g::PTFX_LIST_ENTRIES {
            let w = i / 64;
            let bits = rd::<u64>(used + 8 * w) & !rd::<u64>(disabled + 8 * w);
            if bits & (1 << (i % 64)) == 0 {
                continue;
            }
            let slot = rd::<u16>(game_addr(g::PTFX_LIST_SLOTS) + 2 * i);
            let list = rd::<usize>(game_addr(g::PTFX_LISTS) + 8 * slot as usize);
            if !plausible(list) {
                continue;
            }
            let dict = rd::<usize>(list + l::RULES);
            if !plausible(dict) {
                continue;
            }
            let n = rd::<u16>(dict + l::RULE_COUNT) as usize;
            let hashes = rd::<usize>(dict + l::RULE_HASHES);
            if n == 0 || n > 4096 || !plausible(hashes) {
                continue;
            }
            for k in 0..n {
                out.push((slot, rd::<u32>(hashes + 4 * k)));
            }
        }
    }
    out
}

#[repr(C)]
struct SceneRef([u32; 4]);

fn scene_ref(id: u32) -> SceneRef {
    let mut r = SceneRef([0; 4]);
    r.0[g::anim_scene::REF_ID / 4] = id;
    r
}

fn can_skip(id: u32) -> bool {
    game_fn!(g::ANIM_SCENE_CAN_SKIP, fn(*const SceneRef) -> u8)(&scene_ref(id)) != 0
}

pub fn anim_scenes() -> Vec<AnimSceneInfo> {
    let mut v = read_scenes();
    for s in v.iter_mut() {
        if s.def_skippable && s.script_skippable && !s.was_skipped && is_cutscene(s) {
            s.can_skip = can_skip(s.id);
        }
    }
    v
}

pub fn is_cutscene(s: &AnimSceneInfo) -> bool {
    use g::anim_scene as a;
    s.def_flags & (a::DEF_CUTSCENE | a::DEF_SKIPPABLE) != 0 && (a::STATE_STARTING..=a::STATE_PLAYING).contains(&s.state)
}

pub fn cutscene_camera_states() -> [Option<(u32, bool)>; 3] {
    use g::camera_director as c;
    g::ANIM_SCENE_DIRECTORS.map(|global| {
        unsafe {
            let d = rd::<usize>(game_addr(global));
            plausible(d).then(|| (rd::<u32>(d + c::RENDER_STATE), rd::<u8>(d + c::SUSPENDED) != 0))
        }
    })
}

pub fn cutscene_camera_active() -> bool {
    cutscene_camera_states().iter().flatten().any(|&(state, suspended)| !suspended && state != g::camera_director::NOT_RENDERING)
}

pub fn skip_cutscenes(force: bool) -> u32 {
    use g::anim_scene as a;
    let mut n = 0;
    for s in read_scenes() {
        if !is_cutscene(&s) || s.was_skipped {
            continue;
        }
        if force && !s.script_skippable {
            unsafe {
                if read_scenes().iter().any(|t| t.id == s.id && t.ptr == s.ptr) {
                    let f = (s.ptr + a::FLAGS_496) as *mut u8;
                    *f |= a::SKIPPABLE_BY_SCRIPT;
                }
            }
        }
        if can_skip(s.id) {
            game_fn!(g::ANIM_SCENE_SKIP, fn(*const SceneRef))(&scene_ref(s.id));
            n += 1;
        }
    }
    n
}

use g::{tex_request as tr, txd, txd_store as ts};

fn txd_store() -> usize {
    game_addr(g::TXD_STORE)
}

pub fn txd_key(name: &str) -> u64 {
    let mut s: Vec<u8> = name.bytes().filter(|&b| b != 0).collect();
    s.push(0);
    game_fn!(g::HASH64_NS, fn(u32, *const u8) -> u64)(2, s.as_ptr())
}

pub fn txd_slot(key: u64) -> Option<u32> {
    unsafe {
        let store = txd_store();
        let (entries, buckets) = (rd::<usize>(store + ts::MAP_ENTRIES), rd::<usize>(store + ts::MAP_BUCKETS));
        let n = rd::<u32>(store + ts::MAP_BUCKET_COUNT);
        if !plausible(entries) || !plausible(buckets) || n == 0 {
            return None;
        }
        let mut i = rd::<u32>(buckets + 4 * (key % n as u64) as usize);
        for _ in 0..4096 {
            if i == u32::MAX {
                return None;
            }
            let e = entries + 16 * i as usize;
            if rd::<u64>(e) == key {
                let s = rd::<u32>(e + 8);
                let slot = s & ts::SLOT_MASK;
                return (s != u32::MAX && slot != ts::SLOT_MASK && slot < rd::<u32>(store + ts::SLOT_COUNT)).then_some(slot);
            }
            i = rd::<u32>(e + 12);
        }
        None
    }
}

pub fn txd_dict(slot: u32) -> usize {
    unsafe {
        let store = txd_store();
        if slot >= rd::<u32>(store + ts::SLOT_COUNT) {
            return 0;
        }
        let slots = rd::<usize>(store + ts::SLOTS);
        let size = rd::<u32>(store + ts::SLOT_SIZE) as usize;
        if !plausible(slots) || size < 8 {
            return 0;
        }
        let d = rd::<usize>(slots + size * slot as usize);
        if plausible(d) {
            d
        } else {
            0
        }
    }
}

pub unsafe fn txd_entries(dict: usize) -> Vec<(u32, usize)> {
    let (keys, vals) = (rd::<usize>(dict + txd::KEYS), rd::<usize>(dict + txd::VALUES));
    let n = rd::<u16>(dict + txd::KEY_COUNT).min(rd::<u16>(dict + txd::VALUE_COUNT)) as usize;
    if !plausible(keys) || !plausible(vals) {
        return Vec::new();
    }
    (0..n).map(|i| (rd::<u32>(keys + 4 * i), rd::<usize>(vals + 8 * i))).collect()
}

pub unsafe fn txd_set(dict: usize, index: usize, texture: usize) -> usize {
    let p = rd::<usize>(dict + txd::VALUES) + 8 * index;
    let old = rd::<usize>(p);
    wr(p, texture);
    old
}

pub fn txd_hold(slot: u32, hold: bool) {
    let module = unsafe { rd::<u32>(txd_store() + ts::MODULE) };
    if hold {
        game_fn!(g::STORE_ADD_REF, fn(u32, u32, u32))(module, slot, 2);
    } else {
        game_fn!(g::STORE_REMOVE_REF, fn(u32, u32, u32))(module, slot, 2);
    }
}

fn texture_manager() -> usize {
    let m = unsafe { rd::<usize>(game_addr(g::TEXTURE_MANAGER)) };
    if plausible(m) {
        m
    } else {
        0
    }
}

pub unsafe fn texture_request(name: &str, data: *const u8, len: u32) -> Option<i32> {
    let mgr = texture_manager();
    if mgr == 0 || name.is_empty() || len < 16 {
        return None;
    }
    let mut req = Block::<{ tr::SIZE }>::new();
    req.put(tr::KEY, txd_key(name));
    let s = req.ptr().add(tr::NAME);
    game_fn!(g::STRING_ASSIGN, fn(*mut u8, *const u8, u64))(s, name.as_ptr(), name.len() as u64);
    req.put(tr::DATA, data as usize);
    req.put(tr::LEN, len);
    req.put(tr::SCALE, 1u32);
    req.put(tr::FLAG_A, 1u8);
    let mut id = -1i32;
    let r = game_fn!(g::TEXTURE_REQUEST, fn(usize, *mut i32, *mut u8) -> u32)(mgr, &mut id, req.ptr());
    game_fn!(g::STRING_FREE, fn(*mut u8))(s);
    (r == 4 && id >= 0).then_some(id)
}

pub fn texture_request_state(id: i32) -> Option<(u32, u32)> {
    let mgr = texture_manager();
    if mgr == 0 || id < 0 {
        return None;
    }
    unsafe {
        if id as u32 >= rd::<u32>(mgr + tr::RECORD_COUNT) {
            return None;
        }
        let rec = rd::<usize>(mgr + tr::RECORDS) + tr::RECORD_SIZE * id as usize;
        Some((rd::<u32>(rec + tr::STATE), rd::<u32>(rec + tr::SLOT)))
    }
}

pub fn texture_request_release(id: i32) {
    let mgr = texture_manager();
    if mgr != 0 && id >= 0 {
        game_fn!(g::TEXTURE_RELEASE, fn(usize, i32))(mgr, id);
    }
}

pub fn cam_director() -> usize {
    let d = game_fn!(g::CAM_SCRIPT_DIRECTOR, fn() -> usize)();
    if plausible(d) {
        d
    } else {
        0
    }
}

#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
unsafe extern "C" fn cam_create_entry(_dir: usize, _metadata: u32, _body: usize) -> i32 {
    core::arch::naked_asm!("push rsi", "push rdi", "sub rsp, 0x28", "jmp r8")
}

pub fn cam_create(metadata: u32) -> Option<i32> {
    let dir = cam_director();
    if dir == 0 {
        return None;
    }
    #[cfg(target_arch = "x86_64")]
    {
        let body = game_addr(g::CAM_SCRIPT_CREATE.rva + g::CAM_SCRIPT_CREATE_BODY);
        let h = script_locked(|| unsafe { cam_create_entry(dir, metadata, body) });
        (h >= 0).then_some(h)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = metadata;
        None
    }
}

pub fn cam_destroy(handle: i32) {
    let dir = cam_director();
    if dir != 0 {
        script_locked(|| game_fn!(g::CAM_SCRIPT_DESTROY, fn(usize, i32))(dir, handle));
    }
}

pub fn cam_start_rendering(blend_ms: u32) -> bool {
    let dir = cam_director();
    if dir != 0 {
        game_fn!(g::CAM_DIRECTOR_START_RENDERING, fn(usize, u32, u8))(dir, blend_ms, 1);
    }
    dir != 0
}

pub fn cam_stop_rendering(blend_ms: u32) -> bool {
    let dir = cam_director();
    if dir != 0 {
        game_fn!(g::CAM_DIRECTOR_STOP_RENDERING, fn(usize, u32, u8))(dir, blend_ms, 1);
    }
    dir != 0
}

pub fn cam_render_state() -> Option<u32> {
    let dir = cam_director();
    (dir != 0).then(|| unsafe { rd::<u32>(dir + g::CAM_DIRECTOR_RENDER_STATE) })
}

pub fn script_locked<R>(f: impl FnOnce() -> R) -> R {
    let lock = game_addr(g::SCRIPT_LOCK);
    game_fn!(g::LOCK_ENTER, fn(usize))(lock);
    let r = f();
    game_fn!(g::LOCK_LEAVE, fn(usize))(lock);
    r
}

unsafe fn entity_ready_for_ptfx(entity: usize) -> bool {
    if entity == 0 {
        return true;
    }
    if !plausible(entity) {
        return false;
    }
    let ext = rd::<usize>(entity + 40);
    plausible(ext) && rd::<usize>(ext + 8) != 0
}

pub unsafe fn trigger_particle_effect(effect: u32, entity: usize, bone: i32, at: Vec3, rot: Vec3, scale: f32, colour: Option<[f32; 4]>) -> bool {
    if !entity_ready_for_ptfx(entity) {
        return false;
    }
    let p = Float4([at.x, at.y, at.z, 0.0]);
    let r = Float4([rot.x, rot.y, rot.z, 0.0]);
    if let Some([red, green, blue, alpha]) = colour {
        let o = game_addr(g::PTFX_OVERRIDES);
        wr::<[f32; 4]>(o, [red.clamp(0.0, 1.0), green.clamp(0.0, 1.0), blue.clamp(0.0, 1.0), alpha.clamp(0.0, 1.0)]);
    }
    game_fn!(g::PTFX_TRIGGER, fn(u32, usize, i32, *const Float4, *const Float4, f32, u8, u8, u8, u32))(effect, entity, bone, &p, &r, scale, 0, 0, 0, 0);
    true
}

pub unsafe fn start_looped_particle_effect(effect: u32, entity: usize, bone: i32, at: Vec3, rot: Vec3, scale: f32) -> u32 {
    if !entity_ready_for_ptfx(entity) {
        return 0;
    }
    let p = Float4([at.x, at.y, at.z, 0.0]);
    let r = Float4([rot.x, rot.y, rot.z, 0.0]);
    game_fn!(g::PTFX_LOOPED_START, fn(u32, usize, i32, *const Float4, *const Float4, f32, u8, u8, u8, u32) -> u32)(
        effect, entity, bone, &p, &r, scale, 0, 0, 0, 0,
    )
}

pub fn is_looped_particle_active(handle: u32) -> bool {
    if handle == 0 {
        return false;
    }
    game_fn!(g::PTFX_LOOPED_FIND, fn(u32) -> usize)(handle) != 0
}

pub fn stop_looped_particle_effect(handle: u32) -> bool {
    if handle == 0 {
        return false;
    }
    game_fn!(g::PTFX_LOOPED_STOP, fn(u32) -> u8)(handle) != 0
}

pub fn remove_looped_particle_effect(handle: u32) -> bool {
    if handle == 0 {
        return false;
    }
    game_fn!(g::PTFX_LOOPED_REMOVE, fn(u32) -> u8)(handle) != 0
}

pub fn set_looped_particle_offsets(handle: u32, pos: Vec3, rot: Vec3) {
    if handle == 0 {
        return;
    }
    let p = Float4([pos.x, pos.y, pos.z, 0.0]);
    let r = Float4([rot.x, rot.y, rot.z, 0.0]);
    game_fn!(g::PTFX_LOOPED_SET_OFFSETS, fn(u32, *const Float4, *const Float4))(handle, &p, &r);
}

pub fn set_looped_particle_colour(handle: u32, rgb: [f32; 3]) {
    if handle == 0 {
        return;
    }
    let c = Float4([rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0), 0.0]);
    game_fn!(g::PTFX_LOOPED_SET_COLOUR, fn(u32, *const Float4))(handle, &c);
}

pub fn set_looped_particle_alpha(handle: u32, alpha: f32) {
    if handle == 0 {
        return;
    }
    game_fn!(g::PTFX_LOOPED_SET_ALPHA, fn(u32, f32))(handle, alpha.clamp(0.0, 1.0));
}

pub fn set_looped_particle_scale(handle: u32, scale: f32) {
    if handle == 0 {
        return;
    }
    game_fn!(g::PTFX_LOOPED_SET_SCALE, fn(u32, f32))(handle, scale);
}

pub fn set_looped_particle_evolution(handle: u32, evo_hash: u32, value: f32) {
    if handle == 0 {
        return;
    }
    game_fn!(g::PTFX_LOOPED_SET_EVOLUTION, fn(u32, u32, f32))(handle, evo_hash, value);
}

#[cfg(test)]
mod carry_tests {
    use super::{carry_unlifted, CARRY_LIFT};

    #[test]
    fn a_lift_is_recognised_and_undone() {
        for v in [0, 1, 2, 10, CARRY_LIFT - 1] {
            assert_eq!(carry_unlifted(v), Some(v));
            assert_eq!(carry_unlifted(v + CARRY_LIFT), Some(v));
        }
        assert_eq!(carry_unlifted(-1), None);
        assert_eq!(carry_unlifted(2 * CARRY_LIFT), None);
        assert_eq!(carry_unlifted(i32::MAX), None);
    }
}
