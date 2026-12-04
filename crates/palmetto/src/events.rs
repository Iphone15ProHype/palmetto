use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use palmetto_rt::bus::{self, Bus};
use palmetto_rt::math::Vec3;

pub use palmetto_rt::bus::{Args, ExportInfo, Value};

use crate::entity::{Entity, EntityKind};
use crate::{Error, Game, Model, Ped, Result, Seat, Vehicle, Weapon};

#[derive(Clone, Debug, PartialEq)]
pub struct ModEvent {
    pub name: String,
    pub sender: String,
    pub args: Args,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum GameEvent<'g> {
    PlayerSpawned { ped: Ped<'g> },
    PlayerDied,
    PlayerModelChanged { from: Model, to: Model },
    EnteredVehicle { vehicle: Vehicle<'g>, seat: Seat },
    LeftVehicle { seat: Seat },
    SwitchedSeat { vehicle: Vehicle<'g>, from: Seat, to: Seat },
    WeaponChanged { from: Option<Weapon>, to: Option<Weapon> },
    WantedLevelChanged { from: u32, to: u32 },
    InteriorChanged { from: Option<u32>, to: Option<u32> },
    WaypointSet { x: f32, y: f32 },
    WaypointCleared,
    WaypointReached { x: f32, y: f32 },
    ZoneEntered { zone: String },
    ZoneLeft { zone: String },
}

impl GameEvent<'_> {
    pub fn name(&self) -> &'static str {
        match self {
            GameEvent::PlayerSpawned { .. } => "player_spawned",
            GameEvent::PlayerDied => "player_died",
            GameEvent::PlayerModelChanged { .. } => "player_model_changed",
            GameEvent::EnteredVehicle { .. } => "entered_vehicle",
            GameEvent::LeftVehicle { .. } => "left_vehicle",
            GameEvent::SwitchedSeat { .. } => "switched_seat",
            GameEvent::WeaponChanged { .. } => "weapon_changed",
            GameEvent::WantedLevelChanged { .. } => "wanted_level_changed",
            GameEvent::InteriorChanged { .. } => "interior_changed",
            GameEvent::WaypointSet { .. } => "waypoint_set",
            GameEvent::WaypointCleared => "waypoint_cleared",
            GameEvent::WaypointReached { .. } => "waypoint_reached",
            GameEvent::ZoneEntered { .. } => "zone_entered",
            GameEvent::ZoneLeft { .. } => "zone_left",
        }
    }
}

pub const WAYPOINT_REACHED_M: f32 = 25.0;
const WAYPOINT_CLEARED_NEAR_M: f32 = 60.0;
pub const PLAYER_POLL_MS: u64 = 100;
pub const ENTITY_SCAN_MS: u64 = 250;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemovedEntity {
    pub kind: EntityKind,
    pub address: usize,
    pub slot: u32,
    pub model: Option<Model>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zone {
    Sphere { center: Vec3, radius: f32 },
    Circle { x: f32, y: f32, radius: f32 },
    Box { min: Vec3, max: Vec3 },
}

impl Zone {
    pub fn sphere(center: Vec3, radius: f32) -> Self {
        Zone::Sphere { center, radius }
    }
    pub fn circle(x: f32, y: f32, radius: f32) -> Self {
        Zone::Circle { x, y, radius }
    }
    pub fn between(a: Vec3, b: Vec3) -> Self {
        Zone::Box {
            min: Vec3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)),
            max: Vec3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)),
        }
    }

    pub fn contains(&self, p: Vec3) -> bool {
        match *self {
            Zone::Sphere { center, radius } => {
                let d = Vec3::new(p.x - center.x, p.y - center.y, p.z - center.z);
                d.x * d.x + d.y * d.y + d.z * d.z <= radius * radius
            }
            Zone::Circle { x, y, radius } => (p.x - x) * (p.x - x) + (p.y - y) * (p.y - y) <= radius * radius,
            Zone::Box { min, max } => (min.x..=max.x).contains(&p.x) && (min.y..=max.y).contains(&p.y) && (min.z..=max.z).contains(&p.z),
        }
    }

    fn valid(&self) -> bool {
        let fin = |v: Vec3| v.x.is_finite() && v.y.is_finite() && v.z.is_finite();
        match *self {
            Zone::Sphere { center, radius } => fin(center) && radius.is_finite() && radius > 0.0,
            Zone::Circle { x, y, radius } => x.is_finite() && y.is_finite() && radius.is_finite() && radius > 0.0,
            Zone::Box { min, max } => fin(min) && fin(max) && min.x <= max.x && min.y <= max.y && min.z <= max.z,
        }
    }
}

pub(crate) type EventFn = Box<dyn FnMut(&Game<'_>, &ModEvent) -> Result<()>>;
pub(crate) type GameEventFn = Box<dyn FnMut(&Game<'_>, &GameEvent<'_>) -> Result<()>>;
pub(crate) type CreatedFn = Box<dyn FnMut(&Game<'_>, &Entity<'_>) -> Result<()>>;
pub(crate) type RemovedFn = Box<dyn FnMut(&Game<'_>, &RemovedEntity) -> Result<()>>;
pub(crate) type ExportFn = Box<dyn FnMut(&Game<'_>, &Args) -> Result<Args>>;

pub(crate) struct Export {
    pub(crate) name: String,
    pub(crate) help: String,
    pub(crate) kind: u8,
    pub(crate) run: Option<ExportFn>,
}

#[derive(Default)]
pub(crate) struct Handlers {
    pub(crate) on: Vec<(String, EventFn)>,
    pub(crate) game: Vec<GameEventFn>,
    pub(crate) created: Vec<(EntityKind, CreatedFn)>,
    pub(crate) removed: Vec<(EntityKind, RemovedFn)>,
}

impl Handlers {
    pub(crate) fn is_empty(&self) -> bool {
        self.on.is_empty() && self.game.is_empty() && self.created.is_empty() && self.removed.is_empty()
    }
}

#[derive(Default)]
pub(crate) struct EventState {
    pub(crate) bus: Option<Bus>,
    pub(crate) local: Vec<bus::RawEvent>,
    pub(crate) seen: u64,
    pub(crate) zones: Vec<(String, Zone)>,
    pub(crate) game_paused: bool,
    pub(crate) entities_paused: bool,
}

pub(crate) fn valid_name(name: &str) -> bool {
    bus::name_ok(name) && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-' | b':'))
}

impl crate::Mod {
    pub fn on<F>(&mut self, name: &str, f: F) -> &mut Self
    where
        F: FnMut(&Game<'_>, &ModEvent) -> Result<()> + 'static,
    {
        if name != "*" && !valid_name(name) {
            self.problems.push(alloc::format!("event name `{name}` is not lower-case letters, digits, `_.-:` (max 47); handler not registered"));
        } else {
            self.handlers.on.push((name.to_string(), Box::new(f)));
        }
        self
    }

    pub fn on_game_event<F>(&mut self, f: F) -> &mut Self
    where
        F: FnMut(&Game<'_>, &GameEvent<'_>) -> Result<()> + 'static,
    {
        self.handlers.game.push(Box::new(f));
        self
    }

    pub fn on_entity_created<F>(&mut self, kind: EntityKind, f: F) -> &mut Self
    where
        F: FnMut(&Game<'_>, &Entity<'_>) -> Result<()> + 'static,
    {
        if kind == EntityKind::Building {
            self.problems.push("buildings aren't watched; on_entity_created ignored".to_string());
        } else {
            self.handlers.created.push((kind, Box::new(f)));
        }
        self
    }

    pub fn on_entity_removed<F>(&mut self, kind: EntityKind, f: F) -> &mut Self
    where
        F: FnMut(&Game<'_>, &RemovedEntity) -> Result<()> + 'static,
    {
        if kind == EntityKind::Building {
            self.problems.push("buildings aren't watched; on_entity_removed ignored".to_string());
        } else {
            self.handlers.removed.push((kind, Box::new(f)));
        }
        self
    }

    pub fn zone(&mut self, name: &str, zone: Zone) -> &mut Self {
        if !zone.valid() {
            self.problems.push(alloc::format!("zone `{name}` has a non-finite or empty shape; not added"));
        } else {
            self.zones.retain(|(n, _)| n != name);
            self.zones.push((name.to_string(), zone));
        }
        self
    }

    pub fn export<F>(&mut self, name: &str, help: &str, f: F) -> &mut Self
    where
        F: FnMut(&Game<'_>, &Args) -> Result<Args> + 'static,
    {
        self.add_export(name, help, bus::KIND_EXPORT, Box::new(f))
    }

    pub fn command<F>(&mut self, name: &str, help: &str, f: F) -> &mut Self
    where
        F: FnMut(&Game<'_>, &Args) -> Result<Args> + 'static,
    {
        self.add_export(name, help, bus::KIND_COMMAND, Box::new(f))
    }

    fn add_export(&mut self, name: &str, help: &str, kind: u8, f: ExportFn) -> &mut Self {
        if !valid_name(name) {
            self.problems.push(alloc::format!("export name `{name}` is not lower-case letters, digits, `_.-:` (max 47); not registered"));
        } else if self.exports.iter().any(|e| e.name == name) {
            self.problems.push(alloc::format!("export `{name}` registered twice; keeping the first"));
        } else {
            self.exports.push(Export {
                name: name.to_string(),
                help: help.to_string(),
                kind,
                run: Some(f),
            });
        }
        self
    }
}

impl Game<'_> {
    pub fn emit(&self, name: &str, args: Args) -> Result<()> {
        if !valid_name(name) {
            return Err(Error::InvalidArgument("an event name (lower-case letters, digits, `_.-:`, max 47)"));
        }
        let payload = args.encode();
        if payload.len() > bus::PAYLOAD_LEN {
            return Err(Error::InvalidArgument("event arguments over 448 bytes"));
        }
        let mut s = self.state.borrow_mut();
        match &s.events.bus {
            Some(b) => {
                if !b.post(name, &payload) {
                    return Err(Error::InvalidArgument("event too large"));
                }
            }
            None => {
                let sender = s.info.name.clone();
                if s.events.local.len() >= bus::EVENT_SLOTS {
                    s.events.local.remove(0);
                }
                s.events.local.push(bus::RawEvent { name: name.to_string(), sender, payload });
            }
        }
        Ok(())
    }

    pub fn call_export(&self, module: &str, name: &str, args: &Args) -> Result<Args> {
        match self.call_with_message(module, name, args) {
            Ok(a) => Ok(a),
            Err((e, msg)) => {
                if !msg.is_empty() {
                    crate::log!("call {module}.{name}: {msg}");
                }
                Err(e)
            }
        }
    }

    pub(crate) fn call_with_message(&self, module: &str, name: &str, args: &Args) -> core::result::Result<Args, (Error, String)> {
        let own = self.state.borrow().info.name.clone();
        if module == own {
            return crate::runtime::run_export(self, name, args).map_err(|e| match e {
                ExportError::Missing => (Error::NoSuchExport, String::new()),
                ExportError::Running => (Error::Busy, String::new()),
                ExportError::Failed(m) => (Error::Failed("the export returned an error"), m),
            });
        }
        let entry = {
            let s = self.state.borrow();
            let Some(b) = &s.events.bus else { return Err((Error::NoSuchExport, "no bus between mods".into())) };
            b.entry(module, palmetto_rt::sys::now_ms())
        };
        let Some(entry) = entry else { return Err((Error::NoSuchExport, String::new())) };
        let input = args.encode();
        let mut out = alloc::vec![0u8; bus::OUT_LEN];
        let mut n = 0usize;
        let code = unsafe { entry(bus::KIND_EXPORT as u32, name.as_ptr(), name.len(), input.as_ptr(), input.len(), out.as_mut_ptr(), out.len(), &mut n) };
        let out = &out[..n.min(bus::OUT_LEN)];
        match code {
            bus::CALL_OK => Args::decode(out).ok_or((Error::Failed("the result didn't decode"), String::new())),
            bus::CALL_NO_EXPORT | bus::CALL_NOT_RUNNING => Err((Error::NoSuchExport, String::new())),
            bus::CALL_BUSY => Err((Error::Busy, String::new())),
            bus::CALL_TOO_LARGE => Err((Error::Failed("the result was over 4 KiB"), String::new())),
            bus::CALL_BAD_ARGS => Err((Error::Failed("the arguments didn't decode"), String::new())),
            _ => Err((Error::Failed("the export returned an error"), String::from_utf8_lossy(out).into_owned())),
        }
    }

    pub fn exports(&self) -> Vec<ExportInfo> {
        let s = self.state.borrow();
        match &s.events.bus {
            Some(b) => b.exports(palmetto_rt::sys::now_ms()),
            None => {
                drop(s);
                crate::runtime::local_exports(&self.state.borrow().info.name)
            }
        }
    }

    pub fn mods(&self) -> Vec<(String, String, bool)> {
        let s = self.state.borrow();
        s.events.bus.as_ref().map(|b| b.mods(palmetto_rt::sys::now_ms())).unwrap_or_default()
    }

    pub fn has_bus(&self) -> bool {
        self.state.borrow().events.bus.is_some()
    }

    pub fn set_zone(&self, name: &str, zone: Zone) -> Result<()> {
        if !zone.valid() {
            return Err(Error::InvalidArgument("a zone with a finite, non-empty shape"));
        }
        let mut s = self.state.borrow_mut();
        s.events.zones.retain(|(n, _)| n != name);
        s.events.zones.push((name.to_string(), zone));
        Ok(())
    }

    pub fn remove_zone(&self, name: &str) -> bool {
        let mut s = self.state.borrow_mut();
        let n = s.events.zones.len();
        s.events.zones.retain(|(z, _)| z != name);
        n != s.events.zones.len()
    }

    pub fn watch_game_events(&self, on: bool) {
        self.state.borrow_mut().events.game_paused = !on;
    }

    pub fn watch_entities(&self, on: bool) {
        self.state.borrow_mut().events.entities_paused = !on;
    }

    pub fn zones(&self) -> Vec<(String, Zone)> {
        self.state.borrow().events.zones.clone()
    }
}

pub(crate) enum ExportError {
    Missing,
    Running,
    Failed(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PlayerSnap {
    pub(crate) ped: usize,
    pub(crate) slot: u32,
    pub(crate) dead: bool,
    pub(crate) model: Option<Model>,
    pub(crate) vehicle: Option<(usize, u32, Seat)>,
    pub(crate) weapon: Option<Weapon>,
    pub(crate) wanted: u32,
    pub(crate) interior: Option<u32>,
    pub(crate) waypoint: Option<(f32, f32)>,
    pub(crate) position: Option<Vec3>,
}

pub(crate) fn diff_player(old: &PlayerSnap, new: &PlayerSnap, out: &mut Vec<PlayerChange>) {
    let new_ped = (new.ped, new.slot) != (old.ped, old.slot);
    if new.ped == 0 {
        return;
    }
    if new_ped || (old.dead && !new.dead) {
        out.push(PlayerChange::Spawned);
    }
    if !new_ped && !old.dead && new.dead {
        out.push(PlayerChange::Died);
    }
    if let (Some(a), Some(b)) = (old.model, new.model) {
        if a != b {
            out.push(PlayerChange::Model(a, b));
        }
    }
    match (old.vehicle, new.vehicle) {
        (None, Some((_, _, s))) => out.push(PlayerChange::Entered(s)),
        (Some((_, _, s)), None) => out.push(PlayerChange::Left(s)),
        (Some((va, sa, a)), Some((vb, sb, b))) if (va, sa) != (vb, sb) => {
            out.push(PlayerChange::Left(a));
            out.push(PlayerChange::Entered(b));
        }
        (Some((_, _, a)), Some((_, _, b))) if a != b => out.push(PlayerChange::Switched(a, b)),
        _ => {}
    }
    if old.weapon != new.weapon {
        out.push(PlayerChange::Weapon(old.weapon, new.weapon));
    }
    if old.wanted != new.wanted {
        out.push(PlayerChange::Wanted(old.wanted, new.wanted));
    }
    if old.interior != new.interior {
        out.push(PlayerChange::Interior(old.interior, new.interior));
    }
    match (old.waypoint, new.waypoint) {
        (a, Some(b)) if a != Some(b) => out.push(PlayerChange::WaypointSet(b)),
        (Some(_), None) => out.push(PlayerChange::WaypointCleared),
        _ => {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PlayerChange {
    Spawned,
    Died,
    Model(Model, Model),
    Entered(Seat),
    Left(Seat),
    Switched(Seat, Seat),
    Weapon(Option<Weapon>, Option<Weapon>),
    Wanted(u32, u32),
    Interior(Option<u32>, Option<u32>),
    WaypointSet((f32, f32)),
    WaypointCleared,
}

fn dist2d(p: Vec3, (x, y): (f32, f32)) -> f32 {
    Vec3::new(p.x - x, p.y - y, 0.0).length()
}

type Seen = (usize, u32, Option<Model>);

#[derive(Default)]
pub(crate) struct Watcher {
    player: Option<PlayerSnap>,
    polled: u64,
    reached: Option<(f32, f32)>,
    inside: Vec<String>,
    entities: Vec<(EntityKind, Vec<Seen>)>,
    scanned: u64,
}

impl Watcher {
    pub(crate) fn reset_player(&mut self) {
        self.player = None;
        self.reached = None;
        self.inside.clear();
    }

    pub(crate) fn reset_entities(&mut self) {
        self.entities.clear();
    }

    fn snap(g: &Game<'_>) -> PlayerSnap {
        let Ok(p) = g.player() else { return PlayerSnap::default() };
        let ped = p.entity();
        let mut s = PlayerSnap {
            ped: ped.address(),
            slot: ped.slot(),
            ..PlayerSnap::default()
        };
        s.dead = p.death_state().map(|d| d.is_dead()).unwrap_or(false);
        s.model = p.model().ok();
        s.position = p.position().ok();
        if let Ok(Some(v)) = p.vehicle() {
            let seat = v.occupants().ok().and_then(|o| o.into_iter().find(|(_, o)| o.entity().address() == s.ped).map(|(seat, _)| seat));
            let e = v.entity();
            s.vehicle = Some((e.address(), e.slot(), seat.unwrap_or(Seat::Driver)));
        }
        s.weapon = p.weapon_in_hand().ok().flatten();
        s.wanted = p.wanted_level().unwrap_or(0);
        s.interior = ped.interior().ok().flatten();
        s.waypoint = g.waypoint();
        s
    }

    pub(crate) fn poll<'g>(&mut self, g: &'g Game<'g>, now: u64, out: &mut Vec<GameEvent<'g>>) {
        if now.saturating_sub(self.polled) < PLAYER_POLL_MS {
            return;
        }
        self.polled = now;
        let new = Self::snap(g);
        let Some(old) = self.player.replace(new) else { return };
        let mut changes = Vec::new();
        diff_player(&old, &new, &mut changes);
        let ped = || Ped::from_ptr(new.ped);
        let vehicle = || new.vehicle.and_then(|(a, _, _)| Vehicle::from_ptr(a));
        for c in changes {
            match c {
                PlayerChange::Spawned => {
                    if let Some(ped) = ped() {
                        out.push(GameEvent::PlayerSpawned { ped });
                    }
                }
                PlayerChange::Died => out.push(GameEvent::PlayerDied),
                PlayerChange::Model(from, to) => out.push(GameEvent::PlayerModelChanged { from, to }),
                PlayerChange::Entered(seat) => {
                    if let Some(vehicle) = vehicle() {
                        out.push(GameEvent::EnteredVehicle { vehicle, seat });
                    }
                }
                PlayerChange::Left(seat) => out.push(GameEvent::LeftVehicle { seat }),
                PlayerChange::Switched(from, to) => {
                    if let Some(vehicle) = vehicle() {
                        out.push(GameEvent::SwitchedSeat { vehicle, from, to });
                    }
                }
                PlayerChange::Weapon(from, to) => out.push(GameEvent::WeaponChanged { from, to }),
                PlayerChange::Wanted(from, to) => out.push(GameEvent::WantedLevelChanged { from, to }),
                PlayerChange::Interior(from, to) => out.push(GameEvent::InteriorChanged { from, to }),
                PlayerChange::WaypointSet((x, y)) => out.push(GameEvent::WaypointSet { x, y }),
                PlayerChange::WaypointCleared => {
                    if let (Some(w), Some(p)) = (old.waypoint, new.position) {
                        if self.reached != Some(w) && dist2d(p, w) <= WAYPOINT_CLEARED_NEAR_M {
                            self.reached = Some(w);
                            out.push(GameEvent::WaypointReached { x: w.0, y: w.1 });
                        }
                    }
                    out.push(GameEvent::WaypointCleared);
                }
            }
        }
        if let (Some(w), Some(p)) = (new.waypoint, new.position) {
            if self.reached != Some(w) && dist2d(p, w) <= WAYPOINT_REACHED_M {
                self.reached = Some(w);
                out.push(GameEvent::WaypointReached { x: w.0, y: w.1 });
            }
        }
        if let Some(p) = new.position {
            let zones = g.zones();
            for (name, z) in &zones {
                let was = self.inside.contains(name);
                let is = z.contains(p);
                if is && !was {
                    self.inside.push(name.clone());
                    out.push(GameEvent::ZoneEntered { zone: name.clone() });
                } else if was && !is {
                    self.inside.retain(|n| n != name);
                    out.push(GameEvent::ZoneLeft { zone: name.clone() });
                }
            }
            self.inside.retain(|n| zones.iter().any(|(z, _)| z == n));
        }
    }

    pub(crate) fn scan<'g>(&mut self, g: &'g Game<'g>, now: u64, kinds: &[EntityKind]) -> Scanned<'g> {
        let (mut created, mut removed) = (Vec::new(), Vec::new());
        if kinds.is_empty() || now.saturating_sub(self.scanned) < ENTITY_SCAN_MS {
            return (created, removed);
        }
        self.scanned = now;
        for &kind in kinds {
            let mut cur: Vec<(usize, u32, Entity<'g>)> = g.entities(kind).into_iter().map(|e| (e.address(), e.slot(), e)).collect();
            cur.sort_by_key(|&(a, s, _)| (a, s));
            let Some(i) = self.entities.iter().position(|(k, _)| *k == kind) else {
                let seen = cur.iter().map(|(a, s, e)| (*a, *s, e.model().ok())).collect();
                self.entities.push((kind, seen));
                continue;
            };
            let prev = core::mem::take(&mut self.entities[i].1);
            let (adds, gone) = diff_sorted(&prev, &cur);
            let mut next: Vec<Seen> = Vec::with_capacity(cur.len());
            let mut pi = 0;
            for (a, s, e) in &cur {
                while pi < prev.len() && (prev[pi].0, prev[pi].1) < (*a, *s) {
                    pi += 1;
                }
                let model = if pi < prev.len() && (prev[pi].0, prev[pi].1) == (*a, *s) { prev[pi].2 } else { e.model().ok() };
                next.push((*a, *s, model));
            }
            for j in adds {
                created.push(cur[j].2);
            }
            for j in gone {
                let (address, slot, model) = prev[j];
                removed.push(RemovedEntity { kind, address, slot, model });
            }
            self.entities[i].1 = next;
        }
        (created, removed)
    }
}

pub(crate) type Scanned<'g> = (Vec<Entity<'g>>, Vec<RemovedEntity>);

fn diff_sorted<T, U>(prev: &[(usize, u32, T)], cur: &[(usize, u32, U)]) -> (Vec<usize>, Vec<usize>) {
    let (mut adds, mut gone) = (Vec::new(), Vec::new());
    let (mut i, mut j) = (0, 0);
    while i < prev.len() || j < cur.len() {
        let p = prev.get(i).map(|x| (x.0, x.1));
        let c = cur.get(j).map(|x| (x.0, x.1));
        match (p, c) {
            (Some(p), Some(c)) if p == c => {
                i += 1;
                j += 1;
            }
            (Some(p), Some(c)) if p < c => {
                gone.push(i);
                i += 1;
            }
            (Some(_), None) => {
                gone.push(i);
                i += 1;
            }
            _ => {
                adds.push(j);
                j += 1;
            }
        }
    }
    (adds, gone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones() {
        let s = Zone::sphere(Vec3::new(0.0, 0.0, 0.0), 10.0);
        assert!(s.contains(Vec3::new(6.0, 8.0, 0.0)));
        assert!(!s.contains(Vec3::new(6.0, 8.0, 1.0)));
        let c = Zone::circle(0.0, 0.0, 10.0);
        assert!(c.contains(Vec3::new(6.0, 8.0, 500.0)));
        let b = Zone::between(Vec3::new(10.0, 0.0, 5.0), Vec3::new(0.0, 10.0, -5.0));
        assert!(b.contains(Vec3::new(5.0, 5.0, 0.0)));
        assert!(!b.contains(Vec3::new(5.0, 5.0, 6.0)));
        assert!(!Zone::sphere(Vec3::new(0.0, 0.0, 0.0), 0.0).valid());
        assert!(!Zone::circle(f32::NAN, 0.0, 1.0).valid());
    }

    #[test]
    fn names() {
        assert!(valid_name("kills.total") && valid_name("tp") && valid_name("a-b:c_1"));
        assert!(!valid_name("") && !valid_name("Big") && !valid_name("a b") && !valid_name(&"x".repeat(48)));
    }

    fn snap() -> PlayerSnap {
        PlayerSnap {
            ped: 0x1000,
            slot: 3,
            model: Some(Model::from_hash(1)),
            ..PlayerSnap::default()
        }
    }

    #[test]
    fn player_changes() {
        let mut out = Vec::new();
        let a = snap();
        diff_player(&a, &a, &mut out);
        assert!(out.is_empty());

        let dead = PlayerSnap { dead: true, ..a };
        diff_player(&a, &dead, &mut out);
        assert_eq!(out, vec![PlayerChange::Died]);
        out.clear();
        diff_player(&dead, &a, &mut out);
        assert_eq!(out, vec![PlayerChange::Spawned], "back from dead");
        out.clear();
        let other = PlayerSnap { ped: 0x2000, model: Some(Model::from_hash(2)), ..a };
        diff_player(&dead, &other, &mut out);
        assert_eq!(out, vec![PlayerChange::Spawned, PlayerChange::Model(Model::from_hash(1), Model::from_hash(2))]);
        out.clear();

        let car = PlayerSnap { vehicle: Some((0x5000, 1, Seat::Driver)), ..a };
        diff_player(&a, &car, &mut out);
        assert_eq!(out, vec![PlayerChange::Entered(Seat::Driver)]);
        out.clear();
        let moved = PlayerSnap { vehicle: Some((0x5000, 1, Seat::Passenger(0))), ..a };
        diff_player(&car, &moved, &mut out);
        assert_eq!(out, vec![PlayerChange::Switched(Seat::Driver, Seat::Passenger(0))]);
        out.clear();
        let other_car = PlayerSnap { vehicle: Some((0x6000, 2, Seat::Driver)), ..a };
        diff_player(&moved, &other_car, &mut out);
        assert_eq!(out, vec![PlayerChange::Left(Seat::Passenger(0)), PlayerChange::Entered(Seat::Driver)]);
        out.clear();
        diff_player(&other_car, &a, &mut out);
        assert_eq!(out, vec![PlayerChange::Left(Seat::Driver)]);
        out.clear();

        let w = Some(Weapon::from_hash(7));
        let armed = PlayerSnap { weapon: w, wanted: 2, waypoint: Some((1.0, 2.0)), ..a };
        diff_player(&a, &armed, &mut out);
        assert_eq!(out, vec![PlayerChange::Weapon(None, w), PlayerChange::Wanted(0, 2), PlayerChange::WaypointSet((1.0, 2.0))]);
        out.clear();
        diff_player(&armed, &a, &mut out);
        assert_eq!(out, vec![PlayerChange::Weapon(w, None), PlayerChange::Wanted(2, 0), PlayerChange::WaypointCleared]);
        out.clear();

        let inside = PlayerSnap { interior: Some(0x0100_0007), ..a };
        diff_player(&a, &inside, &mut out);
        assert_eq!(out, vec![PlayerChange::Interior(None, Some(0x0100_0007))]);
        out.clear();

        diff_player(&a, &PlayerSnap::default(), &mut out);
        assert!(out.is_empty(), "no player: nothing");
    }

    #[test]
    fn pool_diff() {
        let prev = [(1usize, 0u32, ()), (5, 1, ()), (9, 2, ())];
        let cur = [(1usize, 0u32, ()), (7, 4, ()), (9, 2, ()), (12, 3, ())];
        assert_eq!(diff_sorted(&prev, &cur), (vec![1, 3], vec![1]));
        assert_eq!(diff_sorted::<(), ()>(&[], &[]), (vec![], vec![]));
        let same_addr_new_slot = [(1usize, 9u32, ())];
        assert_eq!(diff_sorted(&prev[..1], &same_addr_new_slot), (vec![0], vec![0]), "a reused address is a new entity");
    }
}
