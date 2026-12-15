use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::marker::PhantomData;
use core::ops::Deref;

use palmetto_rt::engine::{self, Pool, VehicleParams};
use palmetto_rt::layout::game::{archetype, damage, vehicle_params, SEAT_DRIVER, WANTED_MAX_LEVEL as MAX_WANTED_LEVEL};
use palmetto_rt::math::{self, Vec3};

use crate::entity::{Entity, EntityKind};
use crate::{Error, Model, Result, Weapon};

const VEHICLE_PHYSICS_WAIT_MS: u64 = 5000;
const ARM_TIMEOUT_MS: u64 = 6000;
const MOVIE_RELEASE_STEP_MS: u64 = 1000;
const INVINCIBLE_CHECK_MS: u64 = 1000;
const NO_DAMAGE: [f32; damage::TYPES] = [0.0; damage::TYPES];

#[derive(Default)]
pub(crate) struct State {
    vehicle_params: Vec<(Box<VehicleParams>, u64)>,
    pending_vehicle_physics: Vec<PendingVehiclePhysics>,
    arming: Vec<Arming>,
    invincible: Option<Invincible>,
    abilities: Abilities,
    world: World,
    teleport: Option<Teleport>,
    pub(crate) scheduler: crate::schedule::Scheduler,
    pub(crate) command_index: Option<Vec<(u64, u32)>>,
    pub(crate) info: crate::registry::ModInfo,
    pub(crate) models: crate::streaming::Models,
    following: Vec<Follow>,
    pub(crate) releasing: Vec<(palmetto_rt::ui::Release, u64)>,
    text_room: Vec<(u32, usize)>,
    pub(crate) player_swap: crate::player_ped::Swap,
    pub(crate) storage: crate::storage::Storage,
    pub(crate) profiler: crate::profile::Profiler,
    pub(crate) events: crate::events::EventState,
    pub(crate) textures: Vec<(i32, Vec<u8>)>,
    pub(crate) images: Vec<(u32, alloc::string::String, crate::textures::ImageRect)>,
    pub(crate) page_images: Vec<(u32, u32, alloc::string::String, crate::textures::ImageRect)>,
    pub(crate) prompt_request: Option<crate::prompt::Request>,
    pub(crate) prompt_open: bool,
    pub(crate) menu_page: Option<u32>,
    pub(crate) prompt_cancel: bool,
}

pub(crate) struct Follow {
    pub(crate) blip: u32,
    pub(crate) ent: usize,
    pub(crate) slot: u32,
    pub(crate) pool: Pool,
}

#[derive(Default)]
struct World {
    clock_frozen: bool,
    weather: Option<u32>,
    time_scale: Option<f32>,
    checked: u64,
}

struct Teleport {
    ped: usize,
    slot: u32,
    x: f32,
    y: f32,
    high: f32,
    since: u64,
    vehicle: Option<(usize, u32)>,
}

const TELEPORT_WAIT_MS: u64 = 15000;

#[derive(Default)]
struct Abilities {
    infinite_ammo: bool,
    infinite_stamina: bool,
    run: Option<f32>,
    carry_lifted: bool,
    ped: usize,
    slot: u32,
    checked: u64,
}

impl Abilities {
    fn any(&self) -> bool {
        self.infinite_ammo || self.infinite_stamina || self.run.is_some() || self.carry_lifted
    }

    unsafe fn apply(&self, ped: usize) {
        if self.infinite_ammo {
            engine::set_infinite_ammo(ped, true);
        }
        if self.infinite_stamina && !engine::infinite_stamina(ped) {
            engine::set_infinite_stamina(ped, true);
        }
        if let Some(m) = self.run {
            engine::set_run_multiplier(ped, m);
        }
        if self.carry_lifted && engine::carry_limits_lifted(ped) == Some(false) {
            engine::set_carry_limits_lifted(ped, true);
            crate::log!("weapon slot limit lifted on the player ped");
        }
    }
}

struct Invincible {
    ped: usize,
    slot: u32,
    saved: [f32; damage::TYPES],
    checked: u64,
}

impl Invincible {
    unsafe fn apply(ped: usize, slot: u32, now: u64) -> Self {
        let saved = engine::damage_multipliers(ped).unwrap_or([1.0; damage::TYPES]);
        let saved = if saved == NO_DAMAGE { [1.0; damage::TYPES] } else { saved };
        engine::set_damage_multipliers(ped, &NO_DAMAGE);
        Self {
            ped,
            slot,
            saved,
            checked: now,
        }
    }
}

struct Arming {
    ped: usize,
    slot: u32,
    weapon: Weapon,
    since: u64,
}

struct PendingVehiclePhysics {
    veh: usize,
    slot: u32,
    since: u64,
}

impl State {
    pub(crate) fn with_model_wait(ms: u64) -> Self {
        let mut s = Self::default();
        s.scheduler.model_wait_ms = ms;
        s
    }

    pub(crate) fn service(&mut self, now: u64) {
        self.keep_invincible(now);
        self.keep_abilities(now);
        self.keep_world(now);
        self.finish_teleport(now);
        self.models.service(now);
        self.move_following();
        self.releasing.retain_mut(|(r, next)| {
            if now < *next {
                return true;
            }
            *next = now + MOVIE_RELEASE_STEP_MS;
            !r.step()
        });
        self.storage.service(now);
        while let Some(i) = self
            .vehicle_params
            .iter()
            .position(|(_, t)| now.saturating_sub(*t) >= vehicle_params::KEEP_MS)
        {
            let (p, _) = self.vehicle_params.swap_remove(i);
            p.cleanup();
        }
        self.pending_vehicle_physics.retain(|p| {
            if Pool::Vehicles.slot_of(p.veh) != Some(p.slot) {
                return false;
            }
            unsafe {
                if engine::add_entity_to_world_and_wake(p.veh) {
                    return false;
                }
            }
            now.saturating_sub(p.since) < VEHICLE_PHYSICS_WAIT_MS
        });
        self.arming.retain(|a| {
            if Pool::Peds.slot_of(a.ped) != Some(a.slot) {
                return false;
            }
            unsafe {
                let inv = engine::inventory(a.ped);
                if inv == 0 {
                    return false;
                }
                let item = engine::find_item(inv, a.weapon.hash());
                if item == 0 {
                    if now.saturating_sub(a.since) > ARM_TIMEOUT_MS {
                        crate::log!("{} never appeared in the inventory; not drawing it", a.weapon);
                        return false;
                    }
                    return true;
                }
                if engine::weapons_enabled(a.ped) == Some(false) {
                    engine::enable_weapons(a.ped);
                }
                let direct = engine::draw_item(a.ped, item);
                crate::log!("drawing {} ({} request)", a.weapon, if direct { "equip" } else { "script" });
            }
            false
        });
    }
}

impl State {
    fn keep_world(&mut self, now: u64) {
        let w = &mut self.world;
        if (!w.clock_frozen && w.weather.is_none() && w.time_scale.is_none()) || now.saturating_sub(w.checked) < INVINCIBLE_CHECK_MS {
            return;
        }
        w.checked = now;
        if w.clock_frozen && !engine::clock_frozen() {
            engine::set_clock_frozen(true);
        }
        if let Some(h) = w.weather {
            if engine::weather_index(h).is_some_and(|i| engine::persisting_weather_index() != Some(i)) {
                engine::set_weather(h);
            }
        }
        if let Some(s) = w.time_scale {
            engine::set_time_scale(s);
        }
    }

    fn move_following(&mut self) {
        self.following.retain(|f| {
            if f.pool.slot_of(f.ent) != Some(f.slot) {
                return false;
            }
            let at = unsafe { engine::position(f.ent) };
            engine::gameui::move_point_blip(f.blip, at)
        });
    }

    fn finish_teleport(&mut self, now: u64) {
        let Some(t) = &self.teleport else { return };
        if Pool::Peds.slot_of(t.ped) != Some(t.slot) {
            self.teleport = None;
            return;
        }
        let probe = Vec3::new(t.x, t.y, t.high + 50.0);
        engine::request_collision_at(Vec3::new(t.x, t.y, t.high));
        if let Some(z) = engine::ground_z(probe) {
            match t.vehicle {
                Some((veh, slot)) if Pool::Vehicles.slot_of(veh) == Some(slot) => unsafe {
                    engine::set_entity_position(veh, Vec3::new(t.x, t.y, z + 1.5), true);
                },
                _ => unsafe { engine::set_ped_position(t.ped, Vec3::new(t.x, t.y, z + 1.0), true) },
            };
            crate::log!("teleport: on the ground at ({:.1}, {:.1}, {:.1})", t.x, t.y, z + 1.0);
            self.teleport = None;
        } else if now.saturating_sub(t.since) > TELEPORT_WAIT_MS {
            crate::log!("teleport: the ground didn't load in time; staying at height {:.1}", t.high);
            self.teleport = None;
        } else {
            let hold = Vec3::new(t.x, t.y, t.high);
            match t.vehicle {
                Some((veh, slot)) if Pool::Vehicles.slot_of(veh) == Some(slot) => unsafe {
                    engine::set_entity_position(veh, hold, true);
                },
                _ => unsafe { engine::set_ped_position(t.ped, hold, true) },
            };
        }
    }

    fn keep_abilities(&mut self, now: u64) {
        let a = &mut self.abilities;
        if !a.any() {
            return;
        }
        let ped = engine::local_ped();
        let Some(slot) = Pool::Peds.slot_of(ped) else { return };
        if (ped, slot) != (a.ped, a.slot) || now.saturating_sub(a.checked) >= INVINCIBLE_CHECK_MS {
            unsafe { a.apply(ped) };
            (a.ped, a.slot, a.checked) = (ped, slot, now);
        }
    }

    fn keep_invincible(&mut self, now: u64) {
        let Some(inv) = &mut self.invincible else { return };
        let ped = engine::local_ped();
        let Some(slot) = Pool::Peds.slot_of(ped) else { return };
        unsafe {
            if (ped, slot) != (inv.ped, inv.slot) {
                *inv = Invincible::apply(ped, slot, now);
                crate::log!("invincibility applied to the new player ped");
            } else if now.saturating_sub(inv.checked) >= INVINCIBLE_CHECK_MS {
                inv.checked = now;
                if engine::damage_multipliers(ped) != Some(NO_DAMAGE) {
                    engine::set_damage_multipliers(ped, &NO_DAMAGE);
                    crate::log!("invincibility re-applied (the game had changed it)");
                }
            }
        }
    }
}

pub struct Game<'r> {
    pub(crate) state: &'r RefCell<State>,
    pub(crate) now: u64,
    _main_thread: PhantomData<*const ()>,
}

impl<'r> Game<'r> {
    pub(crate) fn follow(&self, f: Follow) {
        let mut s = self.state.borrow_mut();
        s.following.retain(|x| x.blip != f.blip);
        s.following.push(f);
    }

    pub(crate) fn text_room(&self, label: u32) -> usize {
        self.state.borrow().text_room.iter().find(|x| x.0 == label).map_or(0, |x| x.1)
    }

    pub(crate) fn set_text_room(&self, label: u32, room: usize) {
        let mut s = self.state.borrow_mut();
        match s.text_room.iter_mut().find(|x| x.0 == label) {
            Some(x) => x.1 = x.1.max(room),
            None => s.text_room.push((label, room)),
        }
    }

    pub(crate) fn defer_release(&self, r: palmetto_rt::ui::Release) {
        self.state.borrow_mut().releasing.push((r, self.now + MOVIE_RELEASE_STEP_MS));
    }

    pub(crate) fn unfollow(&self, blip: u32) {
        self.state.borrow_mut().following.retain(|x| x.blip != blip);
    }

    pub(crate) fn new(state: &'r RefCell<State>, now: u64) -> Self {
        Self {
            state,
            now,
            _main_thread: PhantomData,
        }
    }

    pub fn menu_page(&self) -> Option<u32> {
        self.state.borrow().menu_page
    }

    pub fn unload_mod(&self) {
        crate::runtime::request_unload();
    }

    pub fn now_ms(&self) -> u64 {
        self.now
    }

    pub fn mod_info(&self) -> crate::ModInfo {
        self.state.borrow().info.clone()
    }

    pub(crate) fn state(&self) -> &'r RefCell<State> {
        self.state
    }

    pub fn notify(&self, text: &str) -> Result<()> {
        if engine::show_text(text) {
            Ok(())
        } else {
            Err(Error::NotInGame)
        }
    }

    pub fn clock(&self) -> (u32, u32) {
        engine::clock()
    }

    pub fn set_clock(&self, hour: u32, minute: u32) -> Result<()> {
        if hour >= 24 || minute >= 60 {
            return Err(Error::InvalidArgument("the time is 0:00 to 23:59"));
        }
        engine::set_clock(hour, minute);
        Ok(())
    }

    pub fn freeze_clock(&self, frozen: bool) {
        engine::set_clock_frozen(frozen);
        let mut s = self.state.borrow_mut();
        s.world.clock_frozen = frozen;
        s.world.checked = self.now;
    }

    pub fn is_clock_frozen(&self) -> bool {
        engine::clock_frozen()
    }

    pub fn weather_types(&self) -> Vec<(u32, &'static str)> {
        use palmetto_rt::layout::game::WEATHER_NAMES;
        engine::weather_types()
            .into_iter()
            .map(|h| (h, WEATHER_NAMES.iter().find(|&&(n, _)| n == h).map_or("", |&(_, name)| name)))
            .collect()
    }

    pub fn set_weather(&self, hash: u32) -> Result<()> {
        if !engine::set_weather(hash) {
            return Err(Error::InvalidArgument("the game has no such weather"));
        }
        let mut s = self.state.borrow_mut();
        s.world.weather = Some(hash);
        s.world.checked = self.now;
        Ok(())
    }

    pub fn held_weather(&self) -> Option<u32> {
        self.state.borrow().world.weather
    }

    pub fn clear_weather(&self) {
        engine::clear_weather();
        self.state.borrow_mut().world.weather = None;
    }

    pub fn set_slow_motion(&self, scale: Option<f32>) -> Result<()> {
        if let Some(s) = scale {
            if !(0.05..=1.0).contains(&s) {
                return Err(Error::InvalidArgument("the slow-motion scale is 0.05 to 1.0"));
            }
        }
        if !engine::set_time_scale(scale.unwrap_or(1.0)) {
            return Err(Error::Refused("the game is controlling time right now"));
        }
        self.state.borrow_mut().world.time_scale = scale;
        Ok(())
    }

    pub fn is_first_person(&self) -> bool {
        engine::view_mode() == Some(palmetto_rt::layout::game::VIEW_MODE_FIRST_PERSON)
    }

    pub fn set_first_person(&self, on: bool) -> Result<()> {
        use palmetto_rt::layout::game::{VIEW_MODE_FIRST_PERSON, VIEW_MODE_THIRD_PERSON};
        if engine::set_view_mode(if on { VIEW_MODE_FIRST_PERSON } else { VIEW_MODE_THIRD_PERSON }) {
            Ok(())
        } else {
            Err(Error::Refused("the camera isn't ready yet"))
        }
    }

    pub fn slow_motion(&self) -> Option<f32> {
        self.state.borrow().world.time_scale
    }

    pub fn waypoint(&self) -> Option<(f32, f32)> {
        engine::waypoint()
    }

    pub fn clear_area(&self, radius: f32) -> Result<(u32, u32)> {
        if !(0.0..=500.0).contains(&radius) {
            return Err(Error::InvalidArgument("the radius is 0 to 500 m"));
        }
        let me = self.player()?;
        let ped = me.live()?;
        let keep = me.vehicle()?.map_or(0, |v| v.ptr);
        Ok(unsafe { engine::clear_area(engine::position(ped), radius, ped, keep) })
    }

    pub fn player(&self) -> Result<Player<'_>> {
        let ped = Ped::from_ptr(engine::local_ped()).ok_or(Error::NotInGame)?;
        Ok(Player {
            ped,
            state: self.state,
            now: self.now,
        })
    }

    pub fn spawn_vehicle(&self, model: Model, at: Vec3, heading: f32) -> Result<Vehicle<'_>> {
        if !at.is_finite() || !heading.is_finite() {
            return Err(Error::InvalidArgument("position and heading must be finite"));
        }
        let info = engine::lookup_model(model.hash()).ok_or(Error::UnknownModel)?;
        if info.kind != archetype::TYPE_VEHICLE {
            return Err(Error::WrongModelKind);
        }
        self.ensure_loaded(model, info)?;
        let created = engine::create_vehicle(info.id, at, heading);
        self.spawned(model);
        let (ptr, params) = created.ok_or(Error::Refused("vehicle creation"))?;
        if let Some(p) = params {
            self.state.borrow_mut().vehicle_params.push((p, self.now));
        }
        let v = Vehicle::from_ptr(ptr).ok_or(Error::Refused("vehicle creation"))?;
        self.state.borrow_mut().pending_vehicle_physics.push(PendingVehiclePhysics {
            veh: ptr,
            slot: v.slot(),
            since: self.now,
        });
        crate::log!("spawned {model} at ({:.1}, {:.1}, {:.1})", at.x, at.y, at.z);
        Ok(v)
    }

    pub fn seat_player_when_ready(&self, vehicle: &Vehicle<'_>) -> Result<()> {
        let me = self.player()?;
        let (ped, ped_slot) = (me.ptr, me.slot);
        let (veh, veh_slot) = (vehicle.ptr, vehicle.slot);
        let ready = move |g: &Game<'_>| {
            Pool::Vehicles.slot_of(veh) != Some(veh_slot)
                || !g.state().borrow().pending_vehicle_physics.iter().any(|p| p.veh == veh)
        };
        self.when(VEHICLE_PHYSICS_WAIT_MS + 500, ready, move |g, in_time| {
            if Pool::Vehicles.slot_of(veh) != Some(veh_slot) {
                crate::log!("seat: the spawned vehicle is gone; staying on foot");
                return Ok(());
            }
            if Pool::Peds.slot_of(ped) != Some(ped_slot) || engine::local_ped() != ped {
                crate::log!("seat: the player changed before the vehicle was ready; not seating");
                return Ok(());
            }
            if unsafe { engine::ped_vehicle(ped) }.is_some() {
                return Ok(());
            }
            if !in_time {
                crate::log!("seat: the vehicle never got ready; it is beside you, get in yourself");
                return g.notify("The vehicle is beside you: get in yourself");
            }
            if unsafe { engine::seat_ped(ped, veh, SEAT_DRIVER) } {
                crate::log!("seat: in the driver's seat");
                Ok(())
            } else {
                crate::log!("seat: the game refused the seat; the vehicle is beside you");
                g.notify("The vehicle is beside you: get in yourself")
            }
        });
        Ok(())
    }

    pub fn nearest_vehicle(&self, max_distance: f32) -> Result<Vehicle<'_>> {
        if max_distance.is_nan() || max_distance < 0.0 {
            return Err(Error::InvalidArgument("max_distance must be >= 0"));
        }
        let me = self.player()?;
        let here = me.position()?;
        let mine = me.vehicle()?.map(|v| v.ptr);
        let mut best: Option<(f32, usize)> = None;
        for v in Pool::Vehicles.live() {
            if Some(v) == mine {
                continue;
            }
            let d = unsafe { engine::position(v) }.distance(here);
            if d <= max_distance && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, v));
            }
        }
        best.and_then(|(_, v)| Vehicle::from_ptr(v)).ok_or(Error::NotFound)
    }

    pub fn spawn_vehicle_cheat(&self, model: Model) -> Result<()> {
        let info = engine::lookup_model(model.hash()).ok_or(Error::UnknownModel)?;
        if info.kind != archetype::TYPE_VEHICLE {
            return Err(Error::WrongModelKind);
        }
        self.player()?;
        engine::cheat_spawn_vehicle(model.hash());
        crate::log!("asked the game's vehicle cheat for {model}");
        Ok(())
    }

    pub fn max_wanted_level(&self) -> u32 {
        engine::max_wanted_level()
    }

    pub fn set_max_wanted_level(&self, max: u32) -> Result<()> {
        if max > MAX_WANTED_LEVEL {
            return Err(Error::InvalidArgument("the highest wanted level is 6"));
        }
        engine::set_max_wanted_level(max);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ped<'g> {
    pub(crate) ptr: usize,
    pub(crate) slot: u32,
    ent: Entity<'g>,
}

impl<'g> Deref for Ped<'g> {
    type Target = Entity<'g>;
    fn deref(&self) -> &Entity<'g> {
        &self.ent
    }
}

impl<'g> Ped<'g> {
    pub(crate) fn from_ptr(ptr: usize) -> Option<Self> {
        if ptr == 0 {
            return None;
        }
        Pool::Peds
            .slot_of(ptr)
            .map(|slot| Self::from_entity(Entity::known(ptr, slot, EntityKind::Ped)))
    }

    pub(crate) fn from_entity(ent: Entity<'g>) -> Self {
        Self {
            ptr: ent.address(),
            slot: ent.slot(),
            ent,
        }
    }

    pub fn entity(&self) -> Entity<'g> {
        self.ent
    }

    pub fn is_alive(&self) -> bool {
        Pool::Peds.slot_of(self.ptr) == Some(self.slot)
    }

    pub(crate) fn live(&self) -> Result<usize> {
        if self.is_alive() {
            Ok(self.ptr)
        } else {
            Err(Error::EntityGone)
        }
    }

    pub fn position(&self) -> Result<Vec3> {
        Ok(unsafe { engine::position(self.live()?) })
    }

    pub fn heading(&self) -> Result<f32> {
        Ok(unsafe { engine::heading(self.live()?) })
    }

    pub fn ahead(&self, distance: f32) -> Result<Vec3> {
        Ok(self.position()? + math::forward(self.heading()?) * distance)
    }

    pub fn teleport(&self, to: Vec3) -> Result<()> {
        if !to.is_finite() {
            return Err(Error::InvalidArgument("position must be finite"));
        }
        unsafe { engine::set_ped_position(self.live()?, to, true) };
        Ok(())
    }

    pub fn set_heading(&self, heading: f32) -> Result<()> {
        if !heading.is_finite() {
            return Err(Error::InvalidArgument("heading must be finite"));
        }
        unsafe { engine::set_ped_heading(self.live()?, math::wrap_angle(heading)) };
        Ok(())
    }

    pub fn model(&self) -> Result<Model> {
        Ok(Model::from_hash(unsafe { engine::model_of(self.live()?) }))
    }

    pub fn vehicle(&self) -> Result<Option<Vehicle<'_>>> {
        Ok(unsafe { engine::ped_vehicle(self.live()?) }.and_then(Vehicle::from_ptr))
    }
}

#[derive(Clone, Copy)]
pub struct Player<'g> {
    ped: Ped<'g>,
    state: &'g RefCell<State>,
    now: u64,
}

impl<'g> Deref for Player<'g> {
    type Target = Ped<'g>;
    fn deref(&self) -> &Ped<'g> {
        &self.ped
    }
}

impl core::fmt::Debug for Player<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("Player").field(&self.ped).finish()
    }
}

impl Game<'_> {
    pub fn give_weapon(&self, ped: &Ped<'_>, weapon: Weapon, ammo: u32) -> Result<()> {
        if !engine::weapon_exists(weapon.hash()) {
            return Err(Error::UnknownWeapon);
        }
        let p = ped.live()?;
        unsafe {
            let inv = engine::inventory(p);
            if inv == 0 {
                return Err(Error::NoInventory);
            }
            let had = engine::find_item(inv, weapon.hash()) != 0;
            if !engine::add_weapon_item(inv, weapon.hash(), ammo) && !had {
                return Err(Error::Refused("the inventory did not take the weapon"));
            }
        }
        self.state.borrow_mut().arming.push(Arming { ped: p, slot: ped.slot, weapon, since: self.now });
        Ok(())
    }
}

impl Player<'_> {
    pub fn give_weapon(&self, weapon: Weapon, ammo: u32) -> Result<()> {
        if !engine::weapon_exists(weapon.hash()) {
            return Err(Error::UnknownWeapon);
        }
        let ped = self.live()?;
        unsafe {
            let inv = engine::inventory(ped);
            if inv == 0 {
                return Err(Error::NoInventory);
            }
            let had = engine::find_item(inv, weapon.hash()) != 0;
            if !engine::add_weapon_item(inv, weapon.hash(), ammo) && !had {
                return Err(Error::Refused("the inventory did not take the weapon"));
            }
        }
        self.state.borrow_mut().arming.push(Arming {
            ped,
            slot: self.slot,
            weapon,
            since: self.now,
        });
        crate::log!("gave {weapon} with {ammo} rounds");
        Ok(())
    }

    pub fn enter(&self, vehicle: &Vehicle<'_>) -> Result<()> {
        let (ped, veh) = (self.live()?, vehicle.live()?);
        if unsafe { engine::seat_ped(ped, veh, SEAT_DRIVER) } {
            Ok(())
        } else {
            Err(Error::Refused("the player can't be seated"))
        }
    }

    pub fn set_invincible(&self, on: bool) -> Result<()> {
        let ped = self.live()?;
        let mut state = self.state.borrow_mut();
        unsafe {
            match (on, state.invincible.take()) {
                (true, Some(inv)) if (inv.ped, inv.slot) == (ped, self.slot) => state.invincible = Some(inv),
                (true, _) => state.invincible = Some(Invincible::apply(ped, self.slot, self.now)),
                (false, Some(inv)) if (inv.ped, inv.slot) == (ped, self.slot) => engine::set_damage_multipliers(ped, &inv.saved),
                (false, _) => {
                    if engine::damage_multipliers(ped) == Some(NO_DAMAGE) {
                        engine::set_damage_multipliers(ped, &[1.0; damage::TYPES]);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn can_take_weapon(&self, weapon: Weapon) -> Result<bool> {
        let ped = self.live()?;
        Ok(unsafe { engine::can_take_weapon(ped, weapon.hash()) })
    }

    pub fn teleport_to_waypoint(&self) -> Result<()> {
        let ped = self.live()?;
        let (x, y) = engine::waypoint().ok_or(Error::NotFound)?;
        let high = engine::terrain_height(x, y).map_or(1000.0, |h| h + 10.0);
        let vehicle = match self.vehicle()? {
            Some(v) => {
                let veh = v.live()?;
                if !unsafe { engine::set_entity_position(veh, Vec3::new(x, y, high), true) } {
                    return Err(Error::Unsupported("moving this kind of vehicle"));
                }
                Some((veh, v.slot))
            }
            None => {
                unsafe { engine::set_ped_position(ped, Vec3::new(x, y, high), true) };
                None
            }
        };
        self.state.borrow_mut().teleport = Some(Teleport {
            ped,
            slot: self.slot,
            x,
            y,
            high,
            since: self.now,
            vehicle,
        });
        crate::log!("teleport: to the waypoint at ({x:.1}, {y:.1}), waiting at height {high:.1}");
        Ok(())
    }

    pub fn heal(&self) -> Result<()> {
        let ped = self.live()?;
        if unsafe { engine::heal(ped) } {
            Ok(())
        } else {
            Err(Error::Refused("the player is dying"))
        }
    }

    pub fn set_infinite_ammo(&self, on: bool) -> Result<()> {
        let ped = self.live()?;
        if !unsafe { engine::set_infinite_ammo(ped, on) } {
            return Err(Error::NoInventory);
        }
        self.keep(|a| a.infinite_ammo = on);
        Ok(())
    }

    pub fn set_weapon_slot_limit(&self, enabled: bool) -> Result<()> {
        let ped = self.live()?;
        if !unsafe { engine::set_carry_limits_lifted(ped, !enabled) } {
            return Err(Error::NoInventory);
        }
        if enabled {
            let (old, old_slot) = {
                let s = self.state.borrow();
                (s.abilities.ped, s.abilities.slot)
            };
            if old != ped && old != 0 && Pool::Peds.slot_of(old) == Some(old_slot) {
                unsafe { engine::set_carry_limits_lifted(old, false) };
            }
        }
        self.keep(|a| a.carry_lifted = !enabled);
        crate::log!("weapon slot limit {}", if enabled { "on" } else { "off" });
        Ok(())
    }

    pub fn weapon_slot_limit(&self) -> Result<bool> {
        let ped = self.live()?;
        unsafe { engine::carry_limits_lifted(ped) }.map(|lifted| !lifted).ok_or(Error::NoInventory)
    }

    pub fn has_infinite_ammo(&self) -> bool {
        self.state.borrow().abilities.infinite_ammo
    }

    pub fn set_infinite_stamina(&self, on: bool) -> Result<()> {
        let ped = self.live()?;
        unsafe { engine::set_infinite_stamina(ped, on) };
        self.keep(|a| a.infinite_stamina = on);
        Ok(())
    }

    pub fn has_infinite_stamina(&self) -> Result<bool> {
        let ped = self.live()?;
        Ok(unsafe { engine::infinite_stamina(ped) })
    }

    pub fn set_run_speed(&self, multiplier: f32) -> Result<()> {
        if !(1.0..=2.0).contains(&multiplier) {
            return Err(Error::InvalidArgument("the run speed is 1.0 to 2.0"));
        }
        let ped = self.live()?;
        if !unsafe { engine::set_run_multiplier(ped, multiplier) } {
            return Err(Error::Refused("the player has no player state"));
        }
        self.keep(|a| a.run = (multiplier != 1.0).then_some(multiplier));
        Ok(())
    }

    pub fn run_speed(&self) -> f32 {
        self.state.borrow().abilities.run.unwrap_or(1.0)
    }

    fn keep(&self, f: impl FnOnce(&mut Abilities)) {
        let mut state = self.state.borrow_mut();
        let a = &mut state.abilities;
        f(a);
        (a.ped, a.slot, a.checked) = (self.ptr, self.slot, self.now);
    }

    pub fn is_invincible(&self) -> Result<bool> {
        let ped = self.live()?;
        Ok(unsafe { engine::damage_multipliers(ped) } == Some(NO_DAMAGE))
    }

    pub fn wanted_level(&self) -> Result<u32> {
        let ped = self.live()?;
        Ok(unsafe { engine::wanted_level(ped) })
    }

    pub fn set_wanted_level(&self, level: u32) -> Result<()> {
        if level > MAX_WANTED_LEVEL {
            return Err(Error::InvalidArgument("the highest wanted level is 6"));
        }
        let ped = self.live()?;
        unsafe { engine::set_wanted_level(ped, level) };
        Ok(())
    }

    pub fn clear_wanted_level(&self) -> Result<()> {
        let ped = self.live()?;
        unsafe { engine::clear_wanted_level(ped) };
        Ok(())
    }

    pub fn ignored_by_police(&self) -> Result<bool> {
        let ped = self.live()?;
        unsafe { engine::ignored_by_police(ped) }.ok_or(Error::Refused("the player has no wanted state"))
    }

    pub fn set_ignored_by_police(&self, ignored: bool) -> Result<()> {
        let ped = self.live()?;
        if unsafe { engine::set_ignored_by_police(ped, ignored) } {
            Ok(())
        } else {
            Err(Error::Refused("the player has no wanted state"))
        }
    }

    pub fn never_wanted(&self, on: bool) -> Result<()> {
        let ped = self.live()?;
        unsafe {
            if on {
                engine::clear_wanted_level(ped);
            }
            engine::set_max_wanted_level(if on { 0 } else { MAX_WANTED_LEVEL });
        }
        self.set_ignored_by_police(on)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vehicle<'g> {
    ptr: usize,
    pub(crate) slot: u32,
    ent: Entity<'g>,
}

impl<'g> Deref for Vehicle<'g> {
    type Target = Entity<'g>;
    fn deref(&self) -> &Entity<'g> {
        &self.ent
    }
}

impl<'g> Vehicle<'g> {
    pub(crate) fn from_ptr(ptr: usize) -> Option<Self> {
        if ptr == 0 {
            return None;
        }
        Pool::Vehicles
            .slot_of(ptr)
            .map(|slot| Self::from_entity(Entity::known(ptr, slot, EntityKind::Vehicle)))
    }

    pub(crate) fn from_entity(ent: Entity<'g>) -> Self {
        Self {
            ptr: ent.address(),
            slot: ent.slot(),
            ent,
        }
    }

    pub fn entity(&self) -> Entity<'g> {
        self.ent
    }

    pub fn is_alive(&self) -> bool {
        Pool::Vehicles.slot_of(self.ptr) == Some(self.slot)
    }

    pub(crate) fn live(&self) -> Result<usize> {
        if self.is_alive() {
            Ok(self.ptr)
        } else {
            Err(Error::EntityGone)
        }
    }

    pub fn position(&self) -> Result<Vec3> {
        Ok(unsafe { engine::position(self.live()?) })
    }

    pub fn heading(&self) -> Result<f32> {
        Ok(unsafe { engine::heading(self.live()?) })
    }

    pub fn model(&self) -> Result<Model> {
        Ok(Model::from_hash(unsafe { engine::model_of(self.live()?) }))
    }

    pub fn repair(&self) -> Result<()> {
        unsafe { engine::repair_vehicle(self.live()?) };
        Ok(())
    }

    pub fn flip_upright(&self) -> Result<()> {
        if unsafe { engine::flip_upright(self.live()?) } {
            Ok(())
        } else {
            Err(Error::Refused("this kind of vehicle can't be flipped"))
        }
    }

    pub fn boost(&self, speed: f32) -> Result<()> {
        if !speed.is_finite() || !(0.0..=150.0).contains(&speed) {
            return Err(Error::InvalidArgument("the speed is 0 to 150 m/s"));
        }
        if unsafe { engine::set_forward_speed(self.live()?, speed) } {
            Ok(())
        } else {
            Err(Error::Refused("the vehicle has no physics"))
        }
    }

    pub fn set_invincible(&self, on: bool) -> Result<()> {
        let bits = if on { palmetto_rt::layout::game::VEH_DAMAGE_PROOF_ALL } else { 0 };
        if unsafe { engine::set_vehicle_damage_proof(self.live()?, bits) } {
            Ok(())
        } else {
            Err(Error::Refused("the vehicle has no damage state"))
        }
    }

    pub fn is_invincible(&self) -> Result<bool> {
        Ok(unsafe { engine::vehicle_damage_proof(self.live()?) } == Some(palmetto_rt::layout::game::VEH_DAMAGE_PROOF_ALL))
    }
}
