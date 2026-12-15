// Palmetto by Ipontech, built on Z-ROX. GPL-3.0-or-later with an attribution term (GPLv3 7(b)):
// copies and modified versions must keep these credits; see README.md, "License".

#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use palmetto::menu::{Event, Menu, MenuHandler, Page, Row};
use palmetto::Vec3;
use palmetto::{
    catalog, vehicle, CriminalStatus, DamageType, Entity, Error, Flow, Game, Key, Mod, Model,
    RelationshipLevel, Result, TaskId, VehicleModel, Weapon, WeaponModel,
};

const SPAWN_DISTANCE_M: f32 = 5.0;
const INSPECT_RADIUS_M: f32 = 50.0;
const INSPECT_EACH: usize = 5;
const COMPANION_DISTANCE_M: f32 = 3.0;
const PROP_DISTANCE_M: f32 = 2.0;
const COPY_RADIUS_M: f32 = 80.0;

palmetto::register!(register);

fn register(m: &mut Mod) {
    let configured: Option<Choice> = m.setting("vehicle").map(|v| {
        let v = v.trim();
        let hash = match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
            Some(hex) => u64::from_str_radix(&hex.replace('_', ""), 16).ok(),
            None => v.parse::<u64>().ok(),
        };
        match hash {
            Some(h) => Choice::Hash(Model::from_hash(h)),
            None => Choice::Name(v.into()),
        }
    });
    let weapons: Vec<Weapon> = match m.setting("weapons") {
        Some(list) => list
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|w| match w.strip_prefix("0x").map(|h| u32::from_str_radix(&h.replace('_', ""), 16)) {
                Some(Ok(hash)) => Weapon::from_hash(hash),
                _ => Weapon::from_name(w),
            })
            .collect(),
        None => Vec::new(),
    };
    let ammo = m.setting_u64("ammo").map_or(250, |a| a.min(9999) as u32);

    m.action("spawn_vehicle", Key::F5, move |g| {
        let me = g.player()?;
        if me.vehicle()?.is_some() {
            return Err(Error::Refused("already in a vehicle"));
        }
        let model = match &configured {
            Some(Choice::Hash(m)) => *m,
            Some(Choice::Name(name)) => match g.find_vehicle_models(name).first() {
                Some(v) => v.model,
                None => return Err(Error::NotFound),
            },
            None => nearest_vehicle_model(g)?,
        };
        spawn(g, model)
    });

    m.menu(Key::F4, TrainerMenu::default());
    m.on_unload(|g| {
        g.reset_minute_length();
        let _ = g.set_rain_level(None);
        let _ = g.set_traffic_density(None);
        let _ = g.set_parked_vehicle_density(None);
        if g.player_model_changed() {
            let _ = g.restore_player_model();
        }
        if NOCLIP_ON.swap(false, core::sync::atomic::Ordering::Relaxed) {
            if let Ok(me) = g.player() {
                let _ = me.set_invincible(false);
                let _ = me.set_can_ragdoll(true);
                let _ = me.set_velocity(Vec3::new(0.0, 0.0, 0.0));
            }
        }
        Ok(())
    });
    m.on_start(|g| {
        let _ = learn_outfits(g);
        g.every(5000, |g| {
            let _ = learn_outfits(g);
            Ok(Flow::Continue)
        });
        let _ = apply_kept(g);
        g.every(KEEP_EVERY_MS, |g| {
            let _ = apply_kept(g);
            Ok(Flow::Continue)
        });
        g.every(WANTED_CHECK_MS, |g| {
            if kept(g, KEEP_NEVER_WANTED) {
                if let Ok(me) = g.player() {
                    if me.wanted_level().unwrap_or(0) > 0 {
                        let _ = me.never_wanted(true);
                    }
                }
            }
            Ok(Flow::Continue)
        });
        g.after(3000, |g| {
            log_other_currencies(g);
            log_carried_items(g);
            log_story_state(g);
            prepare_avatars(g);
            Ok(())
        });
        g.every(CASH_CHECK_MS, |g| {
            if kept(g, KEEP_INFINITE_CASH) {
                let _ = fill_wallet(g);
            }
            Ok(Flow::Continue)
        });
        g.every(BODY_FIX_EVERY_MS, |g| {
            if kept(g, KEEP_CAR_INDESTRUCTIBLE) {
                let _ = with_vehicle(g, |v| make_indestructible(v, true));
            }
            Ok(Flow::Continue)
        });
        Ok(())
    });

    let companion = m.setting("companion").and_then(parse_hash);
    m.action("spawn_companion", Key::F10, move |g| {
        let me = g.player()?;
        let at = me.ahead(COMPANION_DISTANCE_M)?;
        let model = match companion {
            Some(m) => m,
            None => match g.peds_near(at, COPY_RADIUS_M).first() {
                Some(p) => p.model()?,
                None => me.model()?,
            },
        };
        g.spawn_ped(model, at, me.heading()? + core::f32::consts::PI)?;
        g.notify("Companion spawned")
    });

    let prop = m.setting("prop").and_then(parse_hash);
    m.action("spawn_prop", Key::F11, move |g| {
        let me = g.player()?;
        let at = me.ahead(PROP_DISTANCE_M)?;
        let model = match prop {
            Some(m) => m,
            None => {
                let near = g.objects_near(at, COPY_RADIUS_M);
                near.iter().find_map(|o| o.model().ok().filter(|m| m.hash() != 0)).ok_or(Error::NotFound)?
            }
        };
        g.spawn_object_on_ground(model, at, me.heading()?)?;
        g.notify("Prop placed")
    });

    m.action("give_weapons", Key::F6, move |g| {
        if weapons.is_empty() {
            return Err(Error::InvalidArgument("no weapons configured: set `weapons` in palmetto.toml"));
        }
        let me = g.player()?;
        for w in weapons.iter().rev() {
            me.give_weapon(*w, ammo)?;
        }
        Ok(())
    });

    m.action("clear_wanted", Key::F7, |g| g.player()?.clear_wanted_level());

    m.action("invincible", Key::F9, |g| {
        let me = g.player()?;
        let on = !me.is_invincible()?;
        me.set_invincible(on)?;
        keep(g, KEEP_INVINCIBLE, on)?;
        palmetto::log!("invincible: {}", if on { "on" } else { "off" });
        say(g, if on { "Invincible: on" } else { "Invincible: off" });
        Ok(())
    });

    m.action("never_wanted", Key::F8, |g| {
        let on = !kept(g, KEEP_NEVER_WANTED);
        g.player()?.never_wanted(on)?;
        keep(g, KEEP_NEVER_WANTED, on)?;
        palmetto::log!("never wanted: {}", if on { "on" } else { "off" });
        say(g, if on { "Never wanted: on" } else { "Never wanted: off" });
        Ok(())
    });

    m.action("first_person", palmetto::Chord::new(Key::V).shift(), |g| {
        let on = !g.is_first_person();
        g.set_first_person(on)?;
        palmetto::log!("first person: {}", if on { "on" } else { "off" });
        Ok(())
    });

    m.action("inspect", Key::F12, inspect);
    m.action("look", palmetto::Chord::new(Key::F12).shift(), look);
    m.action("snapshot", palmetto::Chord::new(Key::F12).ctrl(), snapshot);
}

struct Snap {
    ped: usize,
    words: Vec<(&'static str, usize, u32)>,
    flags: Vec<bool>,
}
struct SnapCell(core::cell::UnsafeCell<Option<Snap>>);
unsafe impl Sync for SnapCell {}
static SNAP: SnapCell = SnapCell(core::cell::UnsafeCell::new(None));
const SNAP_MAX_LINES: usize = 400;

fn snapshot(g: &Game<'_>) -> Result<()> {
    let me = g.player()?;
    let ped = me.address();
    let words = me.state_words()?;
    let flags: Vec<bool> = (0..=palmetto::ped_state::CONFIG_FLAG_MAX)
        .map(|f| me.config_flag(f).unwrap_or(false))
        .collect();
    let at = me.position()?;
    let slot = unsafe { &mut *SNAP.0.get() };
    match slot.as_ref() {
        Some(base) if base.ped == ped => {
            palmetto::log!("snapshot: diff vs baseline, ped {ped:#x} at ({:.1}, {:.1}, {:.1}), vehicle {:?}", at.x, at.y, at.z, me.vehicle()?.is_some());
            let mut n = 0;
            for (f, (&a, &b)) in base.flags.iter().zip(flags.iter()).enumerate() {
                if a != b {
                    palmetto::log!("snapshot: config flag {f} {a} -> {b}");
                }
            }
            for (old, new) in base.words.iter().zip(words.iter()) {
                if old.0 == new.0 && old.1 == new.1 && old.2 != new.2 {
                    n += 1;
                    if n <= SNAP_MAX_LINES {
                        palmetto::log!("snapshot: {}+{:#05x} {:#010x} -> {:#010x}", new.0, new.1, old.2, new.2);
                    }
                }
            }
            palmetto::log!("snapshot: {n} word(s) changed");
            say(g, &alloc::format!("Snapshot: {n} changes logged"));
        }
        _ => {
            let on: Vec<alloc::string::String> = flags.iter().enumerate().filter(|(_, &b)| b).map(|(f, _)| alloc::format!("{f}")).collect();
            palmetto::log!("snapshot: baseline for ped {ped:#x} at ({:.1}, {:.1}, {:.1}); config flags on: {}", at.x, at.y, at.z, on.join(","));
            *slot = Some(Snap { ped, words, flags });
            say(g, "Snapshot: baseline saved");
        }
    }
    Ok(())
}

fn look(g: &Game<'_>) -> Result<()> {
    let me = g.player()?;
    let eye = me.position()? + palmetto::Vec3::new(0.0, 0.0, 0.6);
    let ahead = me.ahead(60.0)? + palmetto::Vec3::new(0.0, 0.0, 0.6);
    let text = match g.raycast(eye, ahead, palmetto::query::Hits::EVERYTHING, Some(&me.entity()))? {
        None => alloc::string::String::from("Nothing ahead"),
        Some(hit) => {
            let d = hit.position.distance(eye);
            match hit.entity {
                Some(e) => alloc::format!("{:?} {} at {d:.1} m", e.kind(), e.model()?),
                None => alloc::format!("The world (ground or a building) at {d:.1} m"),
            }
        }
    };
    palmetto::log!("look: {text}");
    g.notify(&text)
}

fn inspect(g: &Game<'_>) -> Result<()> {
    for s in g.pool_stats() {
        palmetto::log!("inspect: {:?} pool {}/{}", s.kind, s.count, s.capacity);
    }
    let here = g.player()?.position()?;
    let line = |e: &Entity<'_>| -> Result<alloc::string::String> {
        let (hp, max) = e.health().unwrap_or((0.0, 0.0));
        Ok(alloc::format!(
            "{:?} {} at {:.1} m, {:.1} m/s, health {hp:.0}/{max:.0}",
            e.kind(),
            e.model()?,
            e.position()?.distance(here),
            e.speed().unwrap_or(0.0),
        ))
    };
    for p in g.nearby_peds(INSPECT_RADIUS_M)?.iter().take(INSPECT_EACH) {
        palmetto::log!("inspect: {}", line(p)?);
    }
    for v in g.nearby_vehicles(INSPECT_RADIUS_M)?.iter().take(INSPECT_EACH) {
        palmetto::log!("inspect: {}", line(v)?);
    }
    for o in g.nearby_objects(INSPECT_RADIUS_M)?.iter().take(INSPECT_EACH) {
        palmetto::log!("inspect: {}{}", line(o)?, if o.is_pickup()? { " (pickup)" } else { "" });
    }
    match g.closest_vehicle(INSPECT_RADIUS_M) {
        Ok(v) => g.notify(&line(&v)?),
        Err(Error::NotFound) => g.notify("No vehicle nearby"),
        Err(e) => Err(e),
    }
}

fn spawn(g: &Game<'_>, model: Model) -> Result<()> {
    let me = g.player()?;
    if me.vehicle()?.is_some() {
        return Err(Error::Refused("already in a vehicle"));
    }
    let car = g.spawn_vehicle(model, me.ahead(SPAWN_DISTANCE_M)?, me.heading()?)?;
    g.seat_player_when_ready(&car)
}

fn unstick(g: &Game<'_>) -> Result<()> {
    let me = g.player()?;
    me.clear_tasks()?;
    let at = me.position()?;
    palmetto::log!("unstuck: cleared the player's tasks at ({:.1}, {:.1}, {:.1})", at.x, at.y, at.z);
    Ok(())
}

const MAIN: u32 = 0;
const SPAWN: u32 = 1;
const PLAYER: u32 = 2;
const VEHICLE: u32 = 3;
const WEAPONS: u32 = 4;
const WORLD: u32 = 5;
const WEATHER: u32 = 6;
const TELEPORT: u32 = 13;
const POLICE: u32 = 14;
const STORY: u32 = 15;
const PEOPLE: u32 = 16;
const WEAPON_LIST: u32 = 17;
const MAIN_PLAYER: usize = 0;
const MAIN_CHARACTER: usize = 1;
const MAIN_VEHICLE: usize = 2;
const MAIN_WEAPONS: usize = 3;
const MAIN_TELEPORT: usize = 4;
const MAIN_POLICE: usize = 5;
const MAIN_WORLD: usize = 6;
const MAIN_STORY: usize = 7;
const MAIN_PEOPLE: usize = 8;
const MAIN_CREDITS: usize = 9;
const MAIN_UNLOAD: usize = 10;
const CREDITS: u32 = 40;
static NOCLIP_ON: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
const TIMES: [(&str, u32); 4] = [("Morning", 8), ("Noon", 12), ("Evening", 19), ("Night", 0)];
const WORLD_FREEZE: usize = TIMES.len();
const WORLD_WEATHER: usize = TIMES.len() + 1;
const WORLD_SLOW: usize = TIMES.len() + 2;
const WORLD_CLOCK_SPEED: usize = TIMES.len() + 3;
const WORLD_TRAFFIC: usize = TIMES.len() + 4;
const WORLD_RAIN: usize = TIMES.len() + 5;
const WORLD_LIGHTNING: usize = TIMES.len() + 6;
const CLOCK_SPEEDS: [(&str, Option<u32>); 4] = [("Normal", None), ("x2", Some(2500)), ("x10", Some(500)), ("x60", Some(83))];
const TRAFFIC_LEVELS: [(&str, Option<f32>); 3] = [("Normal", None), ("Light", Some(0.35)), ("None", Some(0.0))];
const RAIN_LEVELS: [(&str, Option<f32>); 3] = [("Natural", None), ("Dry", Some(0.0)), ("Pouring", Some(1.0))];
const TELEPORT_WAYPOINT: usize = 0;
const TELEPORT_FORWARD: usize = 1;
const TELEPORT_UP: usize = 2;
const TELEPORT_SAVE: usize = 3;
const TELEPORT_FORGET: usize = 4;
const TELEPORT_SPOTS: usize = 5;
const POLICE_NEVER_WANTED: usize = 0;
const POLICE_NO_POLICE: usize = 1;
const POLICE_CLEAR_STARS: usize = 2;
const POLICE_CLEAN_RECORD: usize = 3;
const POLICE_CRIMINAL: usize = 4;
const STORY_SKIP_MISSION: usize = 0;
const STORY_SKIP_CHECKPOINT: usize = 1;
const STORY_SKIP_CUTSCENE: usize = 2;
const STORY_RELATIONSHIP: usize = 3;
const PEOPLE_FLEE: usize = 0;
const PEOPLE_KILL: usize = 1;
const PEOPLE_CLEAR: usize = 2;
const PEOPLE_NO_NPCS: usize = 3;
const WEAPONS_GIVE: usize = 0;
const WEAPONS_EXPLOSIVES: usize = 1;
const WEAPONS_REFILL: usize = 2;
const WEAPONS_REMOVE: usize = 3;
const EXPLOSIVE_WORDS: [&str; 7] = ["explosive", "charge", "c4", "thermite", "dynamite", "bomb", "grenade"];
const EXPLOSIVE_AMMO: u32 = 25;
const CROWD_RADIUS: f32 = 60.0;
const SLOW: f32 = 0.3;
const CLEAR_RADIUS: f32 = 60.0;
const NO_NPCS_RADIUS: f32 = 500.0;
const MENU_AMMO: u32 = 250;
const VEHICLE_SPAWN: usize = 0;
const VEHICLE_REPAIR: usize = 1;
const VEHICLE_FLIP: usize = 2;
const VEHICLE_BOOST: usize = 3;
const VEHICLE_INVINCIBLE: usize = 4;
const VEHICLE_ENGINE: usize = 5;
const VEHICLE_POWER: usize = 6;
const VEHICLE_ENTER_NEAREST: usize = 7;
const POWER_LEVELS: [i64; 5] = [0, 25, 50, 75, 100];
const KEEP_POWER: &str = "keep.power";
const KEEP_CAR_INDESTRUCTIBLE: &str = "keep.car_indestructible";
const BODY_FIX_EVERY_MS: u64 = 400;
const WANTED_CHECK_MS: u64 = 200;
const BOOST_SPEED: f32 = 50.0;
const PLAYER_HEAL: usize = 0;
const PLAYER_INVINCIBLE: usize = 1;
const PLAYER_AMMO: usize = 2;
const PLAYER_STAMINA: usize = 3;
const PLAYER_RUN: usize = 4;
const PLAYER_BULLET: usize = 5;
const PLAYER_FIRE: usize = 6;
const PLAYER_EXPLOSION: usize = 7;
const PLAYER_FALL: usize = 8;
const PLAYER_RAGDOLL: usize = 9;
const PLAYER_NOCLIP: usize = 10;
const PLAYER_ARMOUR: usize = 11;
const PLAYER_FIRST_PERSON: usize = 12;
const PLAYER_FILL_WALLET: usize = 13;
const PLAYER_INFINITE_CASH: usize = 14;
const PLAYER_REMOVE_CASH: usize = 15;
const PLAYER_UNSTICK: usize = 16;
const CASH_REMOVE: u32 = 41;
const CASH_REMOVE_AMOUNTS: [u32; 3] = [100, 1_000, 5_000];
const WALLET_MAX: u32 = 20_000;
const KEEP_INFINITE_CASH: &str = "keep.infinite_cash";
const CASH_CHECK_MS: u64 = 1000;
const OTHER_CURRENCIES: [&str; 12] = [
    "CURRENCY_BANK",
    "CURRENCY_BANK_BALANCE",
    "CURRENCY_BANK_ACCOUNT",
    "CURRENCY_ACCOUNT",
    "CURRENCY_DEBIT",
    "CURRENCY_CARD",
    "CURRENCY_DIRTY_CASH",
    "CURRENCY_DIRTY_MONEY",
    "CURRENCY_MARKED_BILLS",
    "CURRENCY_CHIPS",
    "CURRENCY_CRYPTO",
    "CURRENCY_CASH_BAG",
];

const KEEP_EVERY_MS: u64 = 2000;
const KEEP_INVINCIBLE: &str = "keep.invincible";
const KEEP_NEVER_WANTED: &str = "keep.never_wanted";
const KEEP_NO_POLICE: &str = "keep.no_police";
const NO_POLICE_RADIUS_M: f32 = 250.0;
const POLICE_WORDS: [&str; 6] = ["police", "sheriff", "trooper", "patrol", "swat", "cop"];
const KEEP_CRIMINAL: &str = "keep.criminal";
const KEEP_RELATIONSHIP: &str = "keep.relationship";
const KEEP_SKIP_CHECKPOINT: &str = "keep.skip_checkpoint";
const KEEP_PERV_WARNED: &str = "warned.perv";
const PERV: u32 = 12;
const KEPT_TOGGLES: [(usize, &str); 9] = [
    (PLAYER_INVINCIBLE, KEEP_INVINCIBLE),
    (PLAYER_AMMO, "keep.infinite_ammo"),
    (PLAYER_STAMINA, "keep.infinite_stamina"),
    (PLAYER_RUN, "keep.fast_run"),
    (PLAYER_BULLET, "keep.bulletproof"),
    (PLAYER_FIRE, "keep.fireproof"),
    (PLAYER_EXPLOSION, "keep.explosion_proof"),
    (PLAYER_FALL, "keep.no_fall_damage"),
    (PLAYER_RAGDOLL, "keep.no_ragdoll"),
];

const PERV_PHRASE: &str = "i am a perv";

fn perv_typed(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case(PERV_PHRASE)
}

fn perv_rows(text: &str) -> Vec<Row> {
    let t = text.trim_start().to_ascii_lowercase();
    let done = perv_typed(&t);
    let on_track = PERV_PHRASE.starts_with(t.trim_end());
    let typed = t.trim_end().chars().count().min(PERV_PHRASE.len());
    let (label, detail, mock) = if done {
        ("Confirm", String::from("VERIFIED"), "Perv verified. Press Enter to accept your shame.")
    } else if t.is_empty() {
        ("Type: I am a perv", String::from("0/11"), "Type it out. Every letter. We'll wait.")
    } else if on_track {
        ("Type: I am a perv", alloc::format!("{typed}/11"), "Keep going, you're almost honest with yourself.")
    } else {
        ("Type: I am a perv", String::from("WRONG"), "That's not what it says. Hands shaking, perv?")
    };
    alloc::vec![
        Row::action(label).detail(detail).description(mock),
        Row::action("No, I'm decent").description(
            "Says the one who scrolled all the way down to \"Take off all clothes\". Sure you are, buddy.",
        ),
    ]
}

fn kept(g: &Game<'_>, key: &str) -> bool {
    g.store().get_bool(key).unwrap_or(false)
}

fn keep(g: &Game<'_>, key: &str, on: bool) -> Result<()> {
    if on {
        g.store().set(key, true)
    } else {
        g.store().remove(key);
        Ok(())
    }
}

fn kept_level(g: &Game<'_>, key: &str) -> Option<u32> {
    g.store().get_i64(key).and_then(|l| u32::try_from(l).ok())
}

fn player_toggle_on(me: &palmetto::Player<'_>, row: usize) -> Result<bool> {
    Ok(match row {
        PLAYER_INVINCIBLE => me.is_invincible()?,
        PLAYER_AMMO => me.has_infinite_ammo(),
        PLAYER_STAMINA => me.has_infinite_stamina()?,
        PLAYER_RUN => me.run_speed() > 1.0,
        PLAYER_BULLET => me.is_proof(DamageType::BULLET)?,
        PLAYER_FIRE => me.is_proof(DamageType::FIRE)?,
        PLAYER_EXPLOSION => me.is_proof(DamageType::EXPLOSION)?,
        PLAYER_FALL => me.is_proof(DamageType::FALL)?,
        PLAYER_RAGDOLL => !me.can_ragdoll()?,
        _ => false,
    })
}

fn set_player_toggle(me: &palmetto::Player<'_>, row: usize, on: bool) -> Result<&'static str> {
    match row {
        PLAYER_INVINCIBLE => me.set_invincible(on).map(|_| "Invincible"),
        PLAYER_AMMO => me.set_infinite_ammo(on).map(|_| "Infinite ammo"),
        PLAYER_STAMINA => me.set_infinite_stamina(on).map(|_| "Infinite stamina"),
        PLAYER_RUN => me.set_run_speed(if on { FAST_RUN } else { 1.0 }).map(|_| "Fast run"),
        PLAYER_BULLET => me.set_proof(DamageType::BULLET, on).map(|_| "Bulletproof"),
        PLAYER_FIRE => me.set_proof(DamageType::FIRE, on).map(|_| "Fireproof"),
        PLAYER_EXPLOSION => me.set_proof(DamageType::EXPLOSION, on).map(|_| "Explosion-proof"),
        PLAYER_FALL => me.set_proof(DamageType::FALL, on).map(|_| "No fall damage"),
        PLAYER_RAGDOLL => me.set_can_ragdoll(!on).map(|_| "No ragdoll"),
        _ => Err(Error::InvalidArgument("not a player toggle")),
    }
}

fn never_wanted_holds(g: &Game<'_>, me: &palmetto::Player<'_>) -> bool {
    me.wanted_level().unwrap_or(1) == 0 && g.max_wanted_level() == 0 && me.ignored_by_police().unwrap_or(false)
}

fn apply_kept(g: &Game<'_>) -> Result<()> {
    let me = g.player()?;
    let noclip = NOCLIP_ON.load(core::sync::atomic::Ordering::Relaxed);
    for (row, key) in KEPT_TOGGLES {
        if noclip && (row == PLAYER_INVINCIBLE || row == PLAYER_RAGDOLL) {
            continue;
        }
        if kept(g, key) && !player_toggle_on(&me, row).unwrap_or(true) {
            let _ = set_player_toggle(&me, row, true);
        }
    }
    if kept(g, KEEP_NEVER_WANTED) && !never_wanted_holds(g, &me) {
        let _ = me.never_wanted(true);
    }
    if let Some(status) = kept_level(g, KEEP_CRIMINAL).and_then(CriminalStatus::from_level) {
        if g.criminal_status().ok() != Some(status) {
            let _ = g.set_criminal_status(status);
        }
    }
    if let Some(level) = kept_level(g, KEEP_RELATIONSHIP).and_then(RelationshipLevel::from_level) {
        if g.relationship_level().ok() != Some(level) {
            let _ = g.set_relationship_level(level);
        }
    }
    if kept(g, KEEP_SKIP_CHECKPOINT) {
        let _ = g.set_always_offer_skip_checkpoint(true);
    }
    if kept(g, KEEP_NO_POLICE) {
        police_friendly(g, true);
        let _ = remove_police(g);
    }
    if let Some(level) = g.store().get_i64(KEEP_POWER).filter(|l| *l != 0) {
        let _ = with_vehicle(g, |v| {
            if (v.power_percent().unwrap_or(0.0) - level as f32).abs() > 0.5 {
                v.set_power_percent(level as f32)?;
            }
            Ok(())
        });
    }
    Ok(())
}

fn make_indestructible(v: &palmetto::Vehicle<'_>, on: bool) -> Result<()> {
    if v.is_invincible().unwrap_or(!on) != on {
        v.set_invincible(on)?;
    }
    if v.tyres_can_burst().unwrap_or(on) == on {
        v.set_tyres_can_burst(!on)?;
    }
    if on {
        v.repair()?;
    }
    Ok(())
}

fn power_level(g: &Game<'_>) -> i64 {
    g.store().get_i64(KEEP_POWER).unwrap_or(0)
}

fn power_label(level: i64) -> String {
    let s = alloc::format!("{:.2}", 1.0 + level as f32 / 100.0);
    let s = s.trim_end_matches('0');
    let s = if s.ends_with('.') { alloc::format!("{s}0") } else { String::from(s) };
    alloc::format!("x{s}")
}

static POLICE_MODELS: spin_free::Once = spin_free::Once::new();

mod spin_free {
    use alloc::vec::Vec;
    use core::cell::UnsafeCell;
    pub struct Once(UnsafeCell<Option<Vec<u64>>>);
    unsafe impl Sync for Once {}
    impl Once {
        pub const fn new() -> Self {
            Self(UnsafeCell::new(None))
        }
        pub fn get_or_init(&self, f: impl FnOnce() -> Vec<u64>) -> &[u64] {
            unsafe { (*self.0.get()).get_or_insert_with(f) }
        }
    }
}

fn police_models(g: &Game<'_>) -> &'static [u64] {
    POLICE_MODELS.get_or_init(|| {
        let mut out = Vec::new();
        for v in g.vehicle_models() {
            let text = alloc::format!("{} {}", v.name, v.make).to_ascii_lowercase();
            if POLICE_WORDS.iter().any(|w| text.contains(w)) {
                palmetto::log!("no police: {} ({}) counts as police", v.name, v.make);
                out.push(v.model.hash());
            }
        }
        palmetto::log!("no police: {} police vehicle model(s)", out.len());
        out
    })
}

fn remove_police(g: &Game<'_>) -> Result<()> {
    let police = police_models(g);
    if police.is_empty() {
        return Ok(());
    }
    for v in g.nearby_vehicles(NO_POLICE_RADIUS_M)? {
        let Ok(model) = v.model() else { continue };
        if !police.contains(&model.hash()) {
            continue;
        }
        if let Ok(people) = v.occupants() {
            for (_, p) in people {
                let e: Entity<'_> = *p;
                if let Ok(m) = e.model() {
                    learn_cop_model(g, m.hash());
                }
                let _ = e.delete();
            }
        }
        let e: Entity<'_> = *v;
        let _ = e.delete();
    }
    let cops = cop_models(g);
    if !cops.is_empty() {
        for p in g.nearby_peds(NO_POLICE_RADIUS_M)? {
            let e: Entity<'_> = *p;
            if e.model().is_ok_and(|m| cops.contains(&m.hash())) {
                let _ = e.delete();
            }
        }
    }
    Ok(())
}

const KEEP_COP_MODELS: &str = "learnt.cop_models";

fn cop_models(g: &Game<'_>) -> Vec<u64> {
    g.store()
        .get(KEEP_COP_MODELS)
        .map(|s| s.split(',').filter_map(|h| u64::from_str_radix(h.trim(), 16).ok()).collect())
        .unwrap_or_default()
}

fn learn_cop_model(g: &Game<'_>, hash: u64) {
    let mut all = cop_models(g);
    if all.contains(&hash) {
        return;
    }
    all.push(hash);
    let text: Vec<String> = all.iter().map(|h| alloc::format!("{h:x}")).collect();
    let _ = g.store().set(KEEP_COP_MODELS, text.join(",").as_str());
    palmetto::log!("no police: learnt police people model {hash:x} ({} now)", all.len());
}

fn police_friendly(g: &Game<'_>, on: bool) {
    use palmetto::{Relationship, RelationshipGroup};
    let cop = RelationshipGroup::from_name("COP");
    let rel = if on { Relationship::Respect } else { Relationship::Neutral };
    let _ = g.set_relationship_both(cop, RelationshipGroup::PLAYER, rel);
}
const NOCLIP_SPEED: f32 = 10.0;
const NOCLIP_FAST: f32 = 40.0;
const CHARACTER: u32 = 7;
const RELATIONSHIP: u32 = 8;
const CRIMINAL: u32 = 9;
const CLOTHES: u32 = 10;
const CLOTHES_PART: u32 = 11;
const KNOWN_CLOTHING: [(u32, &str); 2] = [(0x016A_3A89, "Shorts"), (0xD4E2_C10D, "Shirt")];
const CHARACTERS: [(&str, Model); 3] = [
    ("Jason", Model::from_hash(0xFBF1_DAE4_1545_B75D)),
    ("Lucia", Model::from_hash(0x6B13_B6B4_3F95_9856)),
    ("Mandy", Model::from_hash(0x9546_0BFD_B390_7738)),
];
const FAST_RUN: f32 = 1.5;

#[derive(Default)]
struct TrainerMenu {
    vehicles: Vec<VehicleModel>,
    listed: Vec<Model>,
    weapons: Vec<Weapon>,
    weathers: Vec<u32>,
    skip_checkpoint: bool,
    skip_task: Option<TaskId>,
    fixed_relationship: Option<RelationshipLevel>,
    relationship_task: Option<TaskId>,
    fixed_criminal: Option<CriminalStatus>,
    criminal_task: Option<TaskId>,
    noclip_task: Option<TaskId>,
    noclip_restore: Option<(bool, bool)>,
    clothes_before: Option<palmetto::appearance::Outfit>,
    clothes_listed: Vec<u32>,
    clothes_named: usize,
    part_selected: Option<u32>,
    no_npcs: bool,
    no_npcs_task: Option<TaskId>,
    clock_speed: usize,
    traffic: usize,
    rain: usize,
}

fn teleport_to(g: &Game<'_>, to: Vec3) -> Result<()> {
    let me = g.player()?;
    match me.vehicle()? {
        Some(v) => v.set_position(to),
        None => me.teleport(to),
    }
}

fn spot_count(g: &Game<'_>) -> usize {
    g.store().get("spots").and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn teleport_page(g: &Game<'_>) -> Page {
    let mut rows = alloc::vec![
        Row::action("To waypoint").description("Takes you to the waypoint on your map, in your vehicle if you're in one."),
        Row::action("Forward 10 m").description("Through walls and doors."),
        Row::action("Up 50 m").description("Straight up. Watch the landing."),
        Row::action("Save this spot").description("Remembers where you stand. It stays saved."),
        Row::action("Forget saved spots").description("Clears the saved spots."),
    ];
    for n in 1..=spot_count(g) {
        rows.push(Row::action(alloc::format!("Spot {n}")).description("Takes you back to this saved spot."));
    }
    Page::new(TELEPORT, "Teleport", rows)
}

fn weapons_page() -> Page {
    Page::new(
        WEAPONS,
        "Weapons",
        alloc::vec![
            Row::submenu("Give weapon").description("Every weapon you can carry, by name."),
            Row::action("Give explosives").description("Grenades, sticky bombs and charges, for blowing safes."),
            Row::action("Refill ammo").description("Full ammo and a full clip for the weapon in your hand."),
            Row::action("Remove all weapons").description("Empties your weapon wheel."),
        ],
    )
}

fn is_explosive(w: &WeaponModel) -> bool {
    let name = w.name.to_lowercase();
    w.group == "Thrown" || EXPLOSIVE_WORDS.iter().any(|k| name.contains(k))
}

fn give_explosives(g: &Game<'_>) -> Result<(usize, usize)> {
    let me = g.player()?;
    let (mut n, mut refused) = (0, 0);
    for w in g.weapons().iter().filter(|w| is_explosive(w)) {
        let label = w.label();
        if !(me.can_take_weapon(w.weapon).unwrap_or(false) || me.has_weapon(w.weapon).unwrap_or(false)) {
            palmetto::log!("explosives: {label} ({}) can't be carried", w.group);
            refused += 1;
            continue;
        }
        let ammo = me.max_ammo(w.weapon).ok().filter(|&m| m > 0).unwrap_or(EXPLOSIVE_AMMO);
        match me.give_weapon(w.weapon, ammo) {
            Ok(()) => {
                palmetto::log!("explosives: gave {label} ({}) x{ammo}", w.group);
                n += 1;
            }
            Err(e) => {
                palmetto::log!("explosives: {label} ({}) refused: {e:?}", w.group);
                refused += 1;
            }
        }
    }
    Ok((n, refused))
}

fn people_page(no_npcs: bool) -> Page {
    Page::new(
        PEOPLE,
        "People",
        alloc::vec![
            Row::action("Everyone flees").description("Everyone around you runs away from you."),
            Row::action("Kill everyone nearby").description("Everyone within 60 m drops."),
            Row::action("Clear area").description("Removes the traffic and people around you."),
            Row::toggle("No NPCs", no_npcs).description("No traffic, no parked cars, and the people around you keep being removed."),
        ],
    )
}

fn outfit_key(model: Model) -> String {
    alloc::format!("outfit.{:016x}", model.hash())
}

fn item_list(items: &[palmetto::appearance::Item]) -> String {
    items.iter().map(|i| alloc::format!("{:08x}:{}", i.hash, i.variant)).collect::<Vec<_>>().join(",")
}

fn remember_outfit(g: &Game<'_>, name: &str, model: Model, ped: &palmetto::Ped<'_>) -> Result<()> {
    let o = palmetto::appearance::Outfit::of(g, ped)?;
    let items = o.items(g);
    o.release(g);
    if items.is_empty() {
        return Ok(());
    }
    let list = item_list(&items);
    let key = outfit_key(model);
    if g.store().get(&key).as_deref() != Some(list.as_str()) {
        g.store().set(&key, &list)?;
        palmetto::log!("outfit: remembered {name} ({} items)", items.len());
    }
    Ok(())
}

fn learn_outfits(g: &Game<'_>) -> Result<()> {
    if !g.player_model_changed() {
        let me = g.player()?;
        if let Ok(model) = me.model() {
            if let Some(&(name, _)) = CHARACTERS.iter().find(|(_, m)| *m == model) {
                let _ = remember_outfit(g, name, model, &me);
            }
        }
    }
    for ped in g.nearby_peds(150.0)? {
        let Ok(model) = ped.model() else { continue };
        if let Some(&(name, _)) = CHARACTERS.iter().find(|(_, m)| *m == model) {
            let _ = remember_outfit(g, name, model, &ped);
        }
    }
    Ok(())
}

fn outfit_from_list(g: &Game<'_>, list: &str) -> Option<palmetto::appearance::Outfit> {
    if list.is_empty() {
        return None;
    }
    let o = palmetto::appearance::Outfit::new(g).ok()?;
    for part in list.split(',') {
        let (h, v) = part.split_once(':')?;
        let item = palmetto::appearance::Item { hash: u32::from_str_radix(h, 16).ok()?, variant: v.parse().ok()? };
        if o.add(g, item).is_err() {
            o.release(g);
            return None;
        }
    }
    Some(o)
}

fn dress_switched(g: &Game<'_>, name: &'static str, model: Model) -> Result<()> {
    let list = g.store().get(&outfit_key(model));
    if list.is_none() {
        say(g, &alloc::format!("{name} has no outfit yet: get near {name} once and the trainer remembers it"));
        return Ok(());
    }
    dress(g, name, list, false)
}

fn character_page(g: &Game<'_>) -> Page {
    let mut rows: Vec<Row> = CHARACTERS.iter().map(|&(name, _)| Row::action(name)).collect();
    rows.push(Row::action("Yourself").description("Back to your own character."));
    rows.push(Row::action("Take off all clothes").description("Takes off every piece of clothing; head, hair and body stay."));
    rows.push(Row::action("Put clothes back").description("Wear again what you had on before taking clothes off."));
    rows.push(Row::submenu("Clothes").description("Every piece you wear, by name: select one to take it off."));
    rows.push(Row::action("Save the person nearest me").description("Copies the closest person (within 15 m): model and full look."));
    let count = g.store().get("people").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    for n in 1..=count {
        rows.push(Row::action(alloc::format!("Person {n}")).description("Become this saved person, looking exactly as saved."));
    }
    Page::new(CHARACTER, "Character", rows)
}

fn save_nearest_person(g: &Game<'_>) -> Result<(String, usize)> {
    let peds = g.nearby_peds(15.0)?;
    let Some(ped) = peds.first() else {
        say(g, "Nobody within 15 m");
        return Err(Error::NotFound);
    };
    let model = ped.model()?;
    let o = palmetto::appearance::Outfit::of(g, ped)?;
    let items = o.items(g);
    o.release(g);
    let n = g.store().get("people").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0) + 1;
    g.store().set(&alloc::format!("person.{n}"), alloc::format!("{:016x}|{}", model.hash(), item_list(&items)))?;
    g.store().set("people", n)?;
    palmetto::log!("person {n}: saved model {:016x} with {} items", model.hash(), items.len());
    Ok((alloc::format!("Person {n}"), items.len()))
}

fn saved_person(g: &Game<'_>, n: usize) -> Option<(Model, String)> {
    let v = g.store().get(&alloc::format!("person.{n}"))?;
    let (m, list) = v.split_once('|')?;
    Some((Model::from_hash(u64::from_str_radix(m, 16).ok()?), list.into()))
}

fn dress(g: &Game<'_>, name: &str, list: Option<String>, force: bool) -> Result<()> {
    let name: String = name.into();
    let me = g.player()?;
    let own = match palmetto::appearance::Outfit::of(g, &*me) {
        Ok(o) => {
            let items = o.items(g);
            o.release(g);
            items.len()
        }
        Err(_) => 0,
    };
    palmetto::log!("character {name}: wears {own} item(s) of its own");
    if own > 0 && !force {
        return Ok(());
    }
    let Some(outfit) = list.as_deref().and_then(|l| outfit_from_list(g, l)) else {
        return Ok(());
    };
    let who = name.clone();
    let r = outfit.apply(g, &*me, move |g, r| {
        let name = who;
        match &r {
            Ok(()) => palmetto::log!("character {name}: dressed in {name}'s outfit"),
            Err(e) => palmetto::log!("character {name}: dressing failed: {e}"),
        }
        outfit.release(g);
        Ok(())
    });
    if let Err(e) = r {
        palmetto::log!("character {name}: dressing failed: {e}");
        outfit.release(g);
    }
    Ok(())
}

fn noclip_step(g: &Game<'_>, last: &mut u64) -> Result<()> {
    use palmetto::controls;
    let now = g.now_ms();
    let dt = (now.saturating_sub(*last) as f32 / 1000.0).min(0.25);
    *last = now;
    let me = g.player()?;
    let fwd = palmetto::look_direction(g.gameplay_camera().rotation);
    let flat = Vec3::new(fwd.x, fwd.y, 0.0).length().max(1e-3);
    let right = Vec3::new(fwd.y / flat, -fwd.x / flat, 0.0);
    let ahead = -controls::value(g, controls::MOVE_UD);
    let side = controls::value(g, controls::MOVE_LR);
    let mut dir = fwd * ahead + right * side;
    if controls::pressed(g, controls::JUMP) {
        dir = dir + Vec3::new(0.0, 0.0, 1.0);
    }
    if controls::pressed(g, controls::DUCK) {
        dir = dir + Vec3::new(0.0, 0.0, -1.0);
    }
    let speed = if controls::pressed(g, controls::SPRINT) { NOCLIP_FAST } else { NOCLIP_SPEED };
    let pos = me.position()?;
    me.set_position(pos + dir * (speed * dt))?;
    let _ = me.set_velocity(Vec3::new(0.0, 0.0, 0.0));
    let _ = me.set_heading(palmetto::heading_of(fwd));
    Ok(())
}

fn learned_clothing(g: &Game<'_>) -> Vec<u32> {
    g.store()
        .get("clothing")
        .map(|v| v.split(',').filter_map(|h| u32::from_str_radix(h.trim(), 16).ok()).collect())
        .unwrap_or_default()
}

const ITEM_KIND_HAIR: u32 = 0xB9B4_0A57;

fn worn_clothes(g: &Game<'_>, ped: &palmetto::Ped<'_>) -> Result<Vec<(u32, String)>> {
    let o = palmetto::appearance::Outfit::of(g, ped)?;
    let items = o.items(g);
    o.release(g);
    let learned = learned_clothing(g);
    Ok(items
        .into_iter()
        .filter_map(|i| {
            if let Some(&(_, name)) = KNOWN_CLOTHING.iter().find(|(h, _)| *h == i.hash) {
                return Some((i.hash, name.into()));
            }
            if learned.contains(&i.hash) {
                return Some((i.hash, alloc::format!("Clothing {:08x}", i.hash)));
            }
            let info = g.item_info(palmetto::Item::from_hash(i.hash))?;
            if info.is_weapon || info.kind == ITEM_KIND_HAIR {
                return None;
            }
            Some((i.hash, info.name.unwrap_or_else(|| alloc::format!("Item {:08x}", i.hash))))
        })
        .collect())
}

fn fill_wallet(g: &Game<'_>) -> Result<u32> {
    let me = g.player()?;
    let have = me.cash()?;
    if have >= WALLET_MAX {
        return Ok(0);
    }
    me.give_cash(WALLET_MAX - have)?;
    Ok(WALLET_MAX - have)
}

fn log_story_state(g: &Game<'_>) {
    palmetto::log!(
        "story: relationship {:?}, broken {:?}, locked {:?}, criminal profile {:?}; playing as {}",
        g.relationship_level().map(|l| l.label()),
        g.is_relationship_broken(),
        g.is_relationship_locked(),
        g.criminal_status().map(|c| c.label()),
        g.player()
            .and_then(|p| p.model())
            .map(|m| CHARACTERS.iter().find(|(_, c)| *c == m).map_or("someone else", |(n, _)| *n))
            .unwrap_or("?"),
    );
    let here = g.player().and_then(|p| p.position()).ok();
    let mut found = 0;
    if let Ok(peds) = g.nearby_peds(100_000.0) {
        for p in peds {
            let Ok(model) = p.model() else { continue };
            if let Some(&(name, _)) = CHARACTERS.iter().find(|(_, m)| *m == model) {
                found += 1;
                let at = p.position().ok();
                palmetto::log!(
                    "story: {name} is in the world at {:?}, {:.0} m away",
                    at,
                    match (at, here) { (Some(a), Some(h)) => a.distance(h), _ => -1.0 },
                );
            }
        }
    }
    if found == 0 {
        palmetto::log!("story: no Jason, Lucia or Mandy anywhere in the world besides you");
    }
}

fn remove_cash_page(g: &Game<'_>) -> Page {
    let have = g.player().and_then(|p| p.cash()).unwrap_or(0);
    let mut rows: Vec<Row> = CASH_REMOVE_AMOUNTS
        .iter()
        .map(|&a| Row::action(alloc::format!("Remove {}", money_text(a))))
        .collect();
    rows.push(Row::action("Remove all").description("Empties your wallet."));
    Page::new(CASH_REMOVE, alloc::format!("Remove cash ({})", money_text(have)), rows)
}

fn take_cash(g: &Game<'_>, amount: u32) -> Result<u32> {
    let me = g.player()?;
    let start = me.cash()?;
    let mut left = amount.min(start);
    while left > 0 {
        let chunk = left.min(palmetto::items::MAX_COUNT);
        me.remove_item(palmetto::Item::CURRENCY_CASH, chunk)?;
        left -= chunk;
    }
    Ok(start - me.cash()?)
}

fn log_carried_items(g: &Game<'_>) {
    let Ok(items) = g.player().and_then(|p| p.items()) else { return };
    for (item, count) in items {
        if let Some(info) = g.item_info(item) {
            if !info.is_weapon {
                palmetto::log!("items: {:#010x} kind {:#010x} {:?} x{count}", item.hash(), info.kind, info.name);
            }
        }
    }
}

fn log_other_currencies(g: &Game<'_>) {
    let mut found = 0;
    for name in OTHER_CURRENCIES {
        let item = palmetto::Item::from_hash(palmetto::hash::joaat(name));
        if let Some(info) = g.item_info(item) {
            found += 1;
            palmetto::log!("money: the game has {name} ({:?}), you carry {}", info.name, g.player().and_then(|p| p.item_count(item)).unwrap_or(0));
        }
    }
    if found == 0 {
        palmetto::log!("money: no money store besides the wallet among {} names tried", OTHER_CURRENCIES.len());
    }
}

fn money_text(amount: u32) -> String {
    let digits = alloc::format!("{amount}");
    let mut out = String::from("$");
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn say(g: &Game<'_>, msg: &str) {
    palmetto::log!("{msg}");
    let _ = g.notify(msg);
}

impl TrainerMenu {
    fn list(&mut self, query: &str) -> Vec<Row> {
        let found = catalog::search(&self.vehicles, query);
        self.listed = found.iter().map(|v| v.model).collect();
        found
            .into_iter()
            .map(|v| {
                let name = if v.name.is_empty() { v.label() } else { v.name.clone() };
                Row::action(name).detail(v.make.clone())
            })
            .collect()
    }

    fn player_page(&self, g: &Game<'_>) -> Result<Page> {
        let me = g.player()?;
        Ok(Page::new(
            PLAYER,
            "Player",
            alloc::vec![
                Row::action("Heal").description("Full health; gets you up if you're down."),
                Row::toggle("Invincible", me.is_invincible()?).description("You take no damage from anything."),
                Row::toggle("Infinite ammo", me.has_infinite_ammo()).description("No reloading, and ammo never runs out."),
                Row::toggle("Infinite stamina", me.has_infinite_stamina()?).description("Sprint and swim without tiring."),
                Row::toggle("Fast run", me.run_speed() > 1.0).description("Sprint half again as fast."),
                Row::toggle("Bulletproof", me.is_proof(DamageType::BULLET)?).description("Guns don't hurt you."),
                Row::toggle("Fireproof", me.is_proof(DamageType::FIRE)?).description("Fire doesn't hurt you."),
                Row::toggle("Explosion-proof", me.is_proof(DamageType::EXPLOSION)?).description("Explosions don't hurt you."),
                Row::toggle("No fall damage", me.is_proof(DamageType::FALL)?).description("Falls don't hurt you."),
                Row::toggle("No ragdoll", !me.can_ragdoll()?).description("You stay on your feet when hit."),
                Row::toggle("Noclip", self.noclip_task.is_some())
                    .description("Fly through walls where the camera looks. Sprint: faster. Jump: up. Crouch: down."),
                Row::action("Give body armour").description("5 armour plates in your inventory: put one on from there."),
                Row::toggle("First person", g.is_first_person())
                    .description("The game's hidden first-person camera. Shift+V switches it too."),
                Row::action("Fill wallet")
                    .detail(money_text(me.cash().unwrap_or(0)))
                    .description("Cash up to $20,000, the most the wallet holds. The detail is what you carry now."),
                Row::toggle("Infinite cash", kept(g, KEEP_INFINITE_CASH))
                    .description("Your wallet fills back up to $20,000 whenever you spend. Saved."),
                Row::submenu("Remove cash")
                    .detail(money_text(me.cash().unwrap_or(0)))
                    .description("Take money out of your wallet. Turn off Infinite cash first or it fills back up."),
                Row::action("Get unstuck").description("Stops whatever has you stuck, like a car you can't get into or out of."),
            ],
        ))
    }

    fn police_page(&self, g: &Game<'_>) -> Page {
        let crim_desc = match self.fixed_criminal {
            Some(st) => alloc::format!("Fixed at {}.", st.label()),
            None => alloc::string::String::from("Fix Jason & Lucia's criminal profile (1-4)."),
        };
        Page::new(
            POLICE,
            "Police",
            alloc::vec![
                Row::toggle("Never wanted", kept(g, KEEP_NEVER_WANTED))
                    .description("No stars ever: the police ignore every crime. Saved, and held through missions."),
                Row::toggle("No police", kept(g, KEEP_NO_POLICE)).description(
                    "Police cars and officers around you vanish, and any police left leave you alone. Saved.",
                ),
                Row::action("Clear stars").description("Your wanted level goes away now (F7 does the same)."),
                Row::action("Clean criminal record").description(
                    "Clears your stars and the irredeemable warning, and fixes the criminal profile at Professional (4/4).",
                ),
                Row::submenu("Criminal status").description(crim_desc),
            ],
        )
    }

    fn story_page(&self) -> Page {
        let rel_desc = match self.fixed_relationship {
            Some(lvl) => alloc::format!("Fixed at {}.", lvl.label()),
            None => alloc::string::String::from("Fix Jason & Lucia's relationship level (1-4)."),
        };
        Page::new(
            STORY,
            "Story & missions",
            alloc::vec![
                Row::action("Skip mission").description("Passes and skips the current story mission."),
                Row::toggle("Skip checkpoint on fail", self.skip_checkpoint)
                    .description("Always show Skip Checkpoint (X) on the mission fail screen."),
                Row::action("Skip cutscene").description("Skips the current cutscene."),
                Row::submenu("Relationship status").description(rel_desc),
            ],
        )
    }

    fn sync_saved(&mut self, g: &Game<'_>) {
        self.fixed_criminal = kept_level(g, KEEP_CRIMINAL).and_then(CriminalStatus::from_level);
        self.fixed_relationship = kept_level(g, KEEP_RELATIONSHIP).and_then(RelationshipLevel::from_level);
        self.skip_checkpoint = kept(g, KEEP_SKIP_CHECKPOINT);
    }

    fn relationship_rows(&self) -> Vec<Row> {
        let mut rows = alloc::vec![
            Row::action("Natural")
                .detail(if self.fixed_relationship.is_none() { "active" } else { "" })
                .description("Relationship changes naturally."),
        ];
        for level in RelationshipLevel::ALL {
            rows.push(
                Row::action(level.label())
                    .detail(if self.fixed_relationship == Some(level) { "fixed" } else { "" }),
            );
        }
        rows
    }

    fn criminal_rows(&self) -> Vec<Row> {
        let mut rows = alloc::vec![
            Row::action("Natural")
                .detail(if self.fixed_criminal.is_none() { "active" } else { "" })
                .description("Criminal profile changes naturally."),
        ];
        for status in CriminalStatus::ALL {
            rows.push(
                Row::action(status.label())
                    .detail(if self.fixed_criminal == Some(status) { "fixed" } else { "" }),
            );
        }
        rows
    }
}

fn with_vehicle<T>(g: &Game<'_>, f: impl FnOnce(&palmetto::Vehicle<'_>) -> Result<T>) -> Result<T> {
    let me = g.player()?;
    let v = me.vehicle()?.ok_or(Error::Refused("you're not in a vehicle"))?;
    f(&v)
}

impl TrainerMenu {
    fn vehicle_page(g: &Game<'_>) -> Page {
        Page::new(VEHICLE, "Vehicle", Self::vehicle_rows(g))
    }

    fn vehicle_rows(g: &Game<'_>) -> Vec<Row> {
        let indestructible = kept(g, KEEP_CAR_INDESTRUCTIBLE);
        let engine = with_vehicle(g, |v| v.is_engine_on()).unwrap_or(false);
        alloc::vec![
            Row::submenu("Spawn vehicle").description("Every vehicle the game has, by name: it appears next to you, you in it."),
            Row::action("Repair & clean").description("Fixes the vehicle you're in."),
            Row::action("Flip upright").description("Puts it back on its wheels."),
            Row::action("Boost").description("Shoots it forward."),
            Row::toggle("Indestructible vehicle", indestructible)
                .description("Any vehicle you drive: no damage, no dents, tyres never burst. Saved."),
            Row::toggle("Engine", engine).description("Starts or stops the engine; a stopped engine stays off."),
            Row::action("Power")
                .detail(power_label(power_level(g)))
                .description("Top speed and pull, x1 to x2 (the game's most). Select to step up. Saved."),
            Row::action("Get in nearest vehicle").description("Puts you in the driver's seat of the closest vehicle (30 m)."),
        ]
    }
}

impl TrainerMenu {
    fn clothes_page(&mut self, g: &Game<'_>) -> Result<Page> {
        let me = g.player()?;
        let clothes = worn_clothes(g, &*me)?;
        let o = palmetto::appearance::Outfit::of(g, &*me)?;
        let all = o.items(g);
        o.release(g);
        self.clothes_listed = clothes.iter().map(|(h, _)| *h).collect();
        self.clothes_named = clothes.len();
        let mut rows: Vec<Row> = clothes
            .into_iter()
            .map(|(_, name)| Row::action(name).description("Clothing: select to take it off."))
            .collect();
        let mut part = 0;
        for i in all {
            if self.clothes_listed.contains(&i.hash) {
                continue;
            }
            let hair = g.item_info(palmetto::Item::from_hash(i.hash)).is_some_and(|info| info.kind == ITEM_KIND_HAIR);
            part += 1;
            self.clothes_listed.push(i.hash);
            let (label, what) = if hair {
                (alloc::format!("Hair {:08x}", i.hash), "Hair.")
            } else {
                (
                    alloc::format!("Part {part} ({:08x})", i.hash),
                    "Unnamed part: clothes, head or body. Take it off to see; Put clothes back undoes it.",
                )
            };
            rows.push(Row::action(label).description(what));
        }
        if rows.is_empty() {
            rows.push(Row::action("(nothing)").description("Nothing worn."));
        }
        Ok(Page::new(CLOTHES, "Clothes", rows))
    }
}

impl TrainerMenu {
    fn world_page(&self, g: &Game<'_>) -> Page {
        let (h, m) = g.clock();
        let mut rows: Vec<Row> = Vec::new();
        for (name, hour) in TIMES {
            rows.push(Row::action(name).detail(alloc::format!("{hour}:00")));
        }
        rows.push(Row::toggle("Freeze time", g.is_clock_frozen()).description(alloc::format!("Now {h}:{m:02}.")));
        rows.push(Row::submenu("Weather"));
        rows.push(Row::toggle("Slow motion", g.slow_motion().is_some()));
        rows.push(
            Row::action("Time speed").detail(CLOCK_SPEEDS[self.clock_speed].0).description("How fast the clock runs. Select to step."),
        );
        rows.push(
            Row::action("Traffic").detail(TRAFFIC_LEVELS[self.traffic].0).description("How many cars drive around. Select to step."),
        );
        rows.push(Row::action("Rain").detail(RAIN_LEVELS[self.rain].0).description("Hold the rain off or on, whatever the weather."));
        rows.push(Row::action("Lightning").description("A lightning flash, any weather."));
        Page::new(WORLD, "World", rows)
    }
}

const AVATAR_SIZE: u32 = 128;
const MENU_SCALE: f32 = 1.35;
const AVATAR_PX: f32 = 30.0 * MENU_SCALE;
const AVATAR_X: f32 = 64.0 + 16.0 * MENU_SCALE;
const AVATAR_Y: f32 = 64.0 + (91.0 + 4.0) * MENU_SCALE;
const AVATAR_ROW_STEP: f32 = (38.0 + 3.0) * MENU_SCALE;
const AVATAR_IMAGE_IDS: [u32; 2] = [0x5041_4c01, 0x5041_4c02];
const AVATAR_NAMES: [&str; 2] = ["palmetto_pfp_ipontech", "palmetto_pfp_claude"];
fn avatar_name(i: usize, g: &Game<'_>) -> String {
    alloc::format!("{}_{}", AVATAR_NAMES[i], g.now_ms())
}
static AVATAR_PIXELS: [&[u8]; 2] = [include_bytes!("../assets/ipontech.rgba"), include_bytes!("../assets/claude.rgba")];

static AVATARS_REQUESTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn prepare_avatars(g: &Game<'_>) {
    if AVATARS_REQUESTED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    for i in 0..2 {
        let name = avatar_name(i, g);
        let texture = palmetto::textures::hash(&name);
        let made = match g.create_texture(&name, AVATAR_SIZE, AVATAR_SIZE, AVATAR_PIXELS[i]) {
            Ok(t) => t,
            Err(e) => {
                palmetto::log!("credits: profile picture {i} unavailable: {e:?}");
                continue;
            }
        };
        g.when(
            10_000,
            move |g| made.is_ready(g) || made.failed(g),
            move |g, _| {
                let Some(dict) = made.dict(g) else {
                    palmetto::log!("credits: the game couldn't make profile picture {i}");
                    return Ok(());
                };
                let at = palmetto::textures::ImageRect {
                    x: AVATAR_X,
                    y: AVATAR_Y + i as f32 * AVATAR_ROW_STEP,
                    width: AVATAR_PX,
                    height: AVATAR_PX,
                };
                g.show_page_image(CREDITS, AVATAR_IMAGE_IDS[i], dict, texture, at)
            },
        );
    }
}

fn credits_page() -> Page {
    const THANKS: &str = "Built on Z-ROX. Thanks to the Z-ROX authors and contributors.";
    Page::new(
        CREDITS,
        "Credits",
        alloc::vec![
            Row::action("\u{1}Ipontech").detail("Creator & code").description(alloc::format!("Created and coded Palmetto. {THANKS}")),
            Row::action("\u{1}Claude").detail("Code & patching").description(alloc::format!(
                "Helped write and patch Palmetto's code. {THANKS}"
            )),
        ],
    )
}

impl MenuHandler for TrainerMenu {
    fn open(&mut self, _g: &Game<'_>) -> Result<Page> {
        Ok(Page::new(
            MAIN,
            "Palmetto",
            alloc::vec![
                Row::submenu("Player").description("Invincible, infinite ammo and stamina, speed, proofs, noclip, armour, money."),
                Row::submenu("Character").description("Play as someone else, clothes, saved people."),
                Row::submenu("Vehicle").description("Spawn any vehicle, repair, indestructible, power."),
                Row::submenu("Weapons").description("Any weapon, ammo refill."),
                Row::submenu("Teleport").description("Waypoint, forward, up, saved spots."),
                Row::submenu("Police").description("Never wanted, no police, clear stars, criminal record."),
                Row::submenu("World").description("Time, weather, slow motion, clock speed, traffic, rain."),
                Row::submenu("Story & missions").description("Skip missions and cutscenes, relationship status."),
                Row::submenu("People").description("Make everyone flee, clear the area, no NPCs."),
                Row::submenu("Credits").description("Who made Palmetto."),
                Row::action("Unload Palmetto")
                    .description("Switches everything off and stops Palmetto. Start the game again to load a new version."),
            ],
        ))
    }

    fn event(&mut self, g: &Game<'_>, menu: &mut Menu, event: Event) -> Result<()> {
        let on_off = |on: bool| if on { "on" } else { "off" };
        match event {
            Event::Selected { page: VEHICLE, row: VEHICLE_SPAWN } => {
                if self.vehicles.is_empty() {
                    self.vehicles = g.vehicle_models();
                }
                let rows = self.list("");
                menu.push(Page::new(SPAWN, "Spawn vehicle", rows).with_search());
            }
            Event::Selected { page: MAIN, row: MAIN_PLAYER } => menu.push(self.player_page(g)?),
            Event::Selected { page: MAIN, row: MAIN_CHARACTER } => menu.push(character_page(g)),
            Event::Selected { page: MAIN, row: MAIN_TELEPORT } => menu.push(teleport_page(g)),
            Event::Selected { page: MAIN, row: MAIN_POLICE } => {
                self.sync_saved(g);
                menu.push(self.police_page(g))
            }
            Event::Selected { page: MAIN, row: MAIN_STORY } => {
                log_story_state(g);
                self.sync_saved(g);
                menu.push(self.story_page())
            }
            Event::Selected { page: MAIN, row: MAIN_PEOPLE } => menu.push(people_page(self.no_npcs)),
            Event::Selected { page: MAIN, row: MAIN_VEHICLE } => menu.push(Self::vehicle_page(g)),
            Event::Selected { page: MAIN, row: MAIN_WEAPONS } => menu.push(weapons_page()),
            Event::Selected { page: WEAPONS, row: WEAPONS_GIVE } => {
                let me = g.player()?;
                let available: Vec<WeaponModel> = g
                    .weapons()
                    .into_iter()
                    .filter(|w| me.can_take_weapon(w.weapon).unwrap_or(false) || me.has_weapon(w.weapon).unwrap_or(false))
                    .collect();
                self.weapons = available.iter().map(|w| w.weapon).collect();
                let rows = available.iter().map(|w| Row::action(w.label()).detail(w.group.clone())).collect();
                menu.push(Page::new(WEAPON_LIST, "Give weapon", rows).with_search());
            }
            Event::Search { page: WEAPON_LIST, text } => {
                let me = g.player()?;
                let q = text.to_lowercase();
                let available: Vec<WeaponModel> = g
                    .weapons()
                    .into_iter()
                    .filter(|w| me.can_take_weapon(w.weapon).unwrap_or(false) || me.has_weapon(w.weapon).unwrap_or(false))
                    .filter(|w| q.is_empty() || w.label().to_lowercase().contains(&q) || w.group.to_lowercase().contains(&q))
                    .collect();
                self.weapons = available.iter().map(|w| w.weapon).collect();
                let rows = available.iter().map(|w| Row::action(w.label()).detail(w.group.clone())).collect();
                if let Some(p) = menu.page_mut() {
                    p.set_rows(rows);
                }
            }
            Event::Selected { page: WEAPONS, row: WEAPONS_EXPLOSIVES } => {
                let (n, refused) = give_explosives(g)?;
                say(g, &match (n, refused) {
                    (0, 0) => alloc::string::String::from("No explosives found"),
                    (0, _) => alloc::format!("The game refused all {refused} explosives here"),
                    _ => alloc::format!("Gave {n} explosives"),
                });
            }
            Event::Selected { page: WEAPONS, row: WEAPONS_REFILL } => {
                let me = g.player()?;
                let Some(w) = me.weapon_in_hand()? else {
                    say(g, "Hold a weapon first");
                    return Ok(());
                };
                let max = me.max_ammo(w)?;
                me.set_ammo(w, max)?;
                let _ = me.fill_clip(w);
                say(g, &alloc::format!("Ammo refilled: {max} rounds"));
            }
            Event::Selected { page: WEAPONS, row: WEAPONS_REMOVE } => {
                let n = g.player()?.remove_all_weapons()?;
                say(g, &alloc::format!("Removed {n} weapons"));
            }
            Event::Selected { page: MAIN, row: MAIN_WORLD } => menu.push(self.world_page(g)),
            Event::Selected { page: MAIN, row: MAIN_CREDITS } => {
                menu.push(credits_page());
                prepare_avatars(g);
            }
            Event::Selected { page: CREDITS, .. } => {}
            Event::Selected { page: MAIN, row: MAIN_UNLOAD } => {
                say(g, "Palmetto unloaded");
                g.unload_mod();
            }
            Event::Selected { page: TELEPORT, row: TELEPORT_WAYPOINT } => {
                g.player()?.teleport_to_waypoint()?;
                say(g, "Teleporting to the waypoint");
            }
            Event::Selected { page: TELEPORT, row: TELEPORT_FORWARD } => {
                let to = g.player()?.ahead(10.0)?;
                teleport_to(g, to)?;
            }
            Event::Selected { page: TELEPORT, row: TELEPORT_UP } => {
                let to = g.player()?.position()? + Vec3::new(0.0, 0.0, 50.0);
                teleport_to(g, to)?;
            }
            Event::Selected { page: TELEPORT, row: TELEPORT_SAVE } => {
                let n = spot_count(g) + 1;
                g.store().set_vec3(&alloc::format!("spot.{n}"), g.player()?.position()?)?;
                g.store().set("spots", n as i64)?;
                say(g, &alloc::format!("Saved as Spot {n}"));
                if let Some(p) = menu.page_mut() {
                    *p = teleport_page(g);
                }
            }
            Event::Selected { page: TELEPORT, row: TELEPORT_FORGET } => {
                for n in 1..=spot_count(g) {
                    g.store().remove(&alloc::format!("spot.{n}"));
                }
                g.store().remove("spots");
                say(g, "Saved spots forgotten");
                if let Some(p) = menu.page_mut() {
                    *p = teleport_page(g);
                }
            }
            Event::Selected { page: TELEPORT, row } if row >= TELEPORT_SPOTS => {
                let n = row - TELEPORT_SPOTS + 1;
                let Some(to) = g.store().get_vec3(&alloc::format!("spot.{n}")) else { return Ok(()) };
                teleport_to(g, to)?;
                say(g, &alloc::format!("Spot {n}"));
            }
            Event::Selected { page: WORLD, row: WORLD_CLOCK_SPEED } => {
                self.clock_speed = (self.clock_speed + 1) % CLOCK_SPEEDS.len();
                let (name, ms) = CLOCK_SPEEDS[self.clock_speed];
                match ms {
                    Some(ms) => g.set_minute_length(ms)?,
                    None => g.reset_minute_length(),
                }
                say(g, &alloc::format!("Time speed: {name}"));
                let page = self.world_page(g);
                if let Some(p) = menu.page_mut() {
                    p.set_rows(page.rows);
                }
            }
            Event::Selected { page: WORLD, row: WORLD_TRAFFIC } => {
                self.traffic = (self.traffic + 1) % TRAFFIC_LEVELS.len();
                let (name, level) = TRAFFIC_LEVELS[self.traffic];
                if !self.no_npcs {
                    g.set_traffic_density(level)?;
                }
                say(g, &alloc::format!("Traffic: {name}"));
                let page = self.world_page(g);
                if let Some(p) = menu.page_mut() {
                    p.set_rows(page.rows);
                }
            }
            Event::Selected { page: WORLD, row: WORLD_RAIN } => {
                self.rain = (self.rain + 1) % RAIN_LEVELS.len();
                let (name, level) = RAIN_LEVELS[self.rain];
                g.set_rain_level(level)?;
                say(g, &alloc::format!("Rain: {name}"));
                let page = self.world_page(g);
                if let Some(p) = menu.page_mut() {
                    p.set_rows(page.rows);
                }
            }
            Event::Selected { page: WORLD, row: WORLD_LIGHTNING } => g.lightning_flash(),
            Event::Selected { page: PEOPLE, row: PEOPLE_FLEE } => {
                let me = g.player()?.entity();
                let mut n = 0;
                for p in g.nearby_peds(CROWD_RADIUS)? {
                    if p.flee_from(&me).is_ok() {
                        n += 1;
                    }
                }
                say(g, &alloc::format!("{n} people run"));
            }
            Event::Selected { page: PEOPLE, row: PEOPLE_KILL } => {
                let mut n = 0;
                for p in g.nearby_peds(CROWD_RADIUS)? {
                    if p.kill().is_ok() {
                        n += 1;
                    }
                }
                say(g, &alloc::format!("{n} people down"));
            }
            Event::Selected { page: VEHICLE, row: VEHICLE_ENTER_NEAREST } => {
                let me = g.player()?;
                let v = g.closest_vehicle(30.0)?;
                me.put_in_vehicle(&v, palmetto::Seat::Driver)?;
            }
            Event::Toggled { page: PLAYER, row: PLAYER_FIRST_PERSON, on } => {
                g.set_first_person(on)?;
                palmetto::log!("first person: {} (view mode now {})", on_off(on), if g.is_first_person() { "first person" } else { "other" });
                say(g, &alloc::format!("First person: {}", on_off(on)));
            }
            Event::Selected { page: PLAYER, row: PLAYER_REMOVE_CASH } => menu.push(remove_cash_page(g)),
            Event::Selected { page: CASH_REMOVE, row } => {
                let have = g.player()?.cash()?;
                let amount = CASH_REMOVE_AMOUNTS.get(row).copied().unwrap_or(have);
                let taken = take_cash(g, amount)?;
                let left = g.player()?.cash()?;
                palmetto::log!("money: removed {taken} cash, {left} left");
                say(g, &alloc::format!("Removed {}, {} left", money_text(taken), money_text(left)));
                if let Some(p) = menu.page_mut() {
                    *p = remove_cash_page(g);
                }
            }
            Event::Selected { page: PLAYER, row: PLAYER_UNSTICK } => {
                unstick(g)?;
                say(g, "Unstuck");
            }
            Event::Selected { page: PLAYER, row: PLAYER_ARMOUR } => {
                g.player()?.give_armour(5)?;
                say(g, "5 body armour in your inventory: put one on from there");
            }
            Event::Selected { page: WORLD, row } if row < TIMES.len() => {
                let (name, hour) = TIMES[row];
                g.set_clock(hour, 0)?;
                say(g, &alloc::format!("{name} ({hour}:00)"));
            }
            Event::Toggled { page: WORLD, row: WORLD_FREEZE, on } => {
                g.freeze_clock(on);
                say(g, &alloc::format!("Freeze time: {}", on_off(on)));
            }
            Event::Toggled { page: WORLD, row: WORLD_SLOW, on } => {
                g.set_slow_motion(on.then_some(SLOW))?;
                say(g, &alloc::format!("Slow motion: {}", on_off(on)));
            }
            Event::Selected { page: PEOPLE, row: PEOPLE_CLEAR } => {
                let (vehicles, people) = g.clear_area(CLEAR_RADIUS)?;
                say(g, &alloc::format!("Cleared {vehicles} vehicles and {people} people"));
            }
            Event::Toggled { page: PEOPLE, row: PEOPLE_NO_NPCS, on } => {
                if let Some(id) = self.no_npcs_task.take() {
                    g.cancel(id);
                }
                self.no_npcs = on;
                let density = if on { Some(0.0) } else { None };
                g.set_traffic_density(if on { density } else { TRAFFIC_LEVELS[self.traffic].1 })?;
                g.set_parked_vehicle_density(density)?;
                if on {
                    let _ = g.clear_area(NO_NPCS_RADIUS);
                    self.no_npcs_task = Some(g.every(250, |g| {
                        let _ = g.set_traffic_density(Some(0.0));
                        let _ = g.set_parked_vehicle_density(Some(0.0));
                        let _ = g.clear_area(NO_NPCS_RADIUS);
                        Ok(Flow::Continue)
                    }));
                }
                say(g, &alloc::format!("No NPCs: {}", on_off(on)));
            }
            Event::Selected { page: STORY, row: STORY_SKIP_MISSION } => {
                if g.skip_mission()? {
                    say(g, "Skipping mission...");
                } else {
                    say(g, "No active mission to skip");
                }
            }
            Event::Toggled { page: STORY, row: STORY_SKIP_CHECKPOINT, on } => {
                if let Some(id) = self.skip_task.take() {
                    g.cancel(id);
                }
                let applied = g.set_always_offer_skip_checkpoint(on)?;
                self.skip_checkpoint = on;
                keep(g, KEEP_SKIP_CHECKPOINT, on)?;
                if on {
                    self.skip_task = Some(g.every(2000, |g| {
                        let _ = g.set_always_offer_skip_checkpoint(true);
                        Ok(Flow::Continue)
                    }));
                    if applied {
                        say(g, "Skip checkpoint on fail: on");
                    } else {
                        say(g, "Skip checkpoint on fail: on (waiting for mission)");
                    }
                } else {
                    say(g, "Skip checkpoint on fail: off");
                }
            }
            Event::Selected { page: STORY, row: STORY_SKIP_CUTSCENE } => {
                if g.skip_cutscene()? {
                    say(g, "Skipped cutscene");
                } else {
                    say(g, "No skippable cutscene");
                }
            }
            Event::Selected { page: WORLD, row: WORLD_WEATHER } => {
                let types: alloc::vec::Vec<_> = g.weather_types().into_iter().filter(|&(_, name)| !name.is_empty()).collect();
                let held = g.held_weather();
                self.weathers = types.iter().map(|&(h, _)| h).collect();
                let mut rows = alloc::vec![Row::action("Natural").description("The weather changes by itself.")];
                rows.extend(types.iter().map(|&(h, name)| {
                    let label = if name.is_empty() { alloc::format!("{h:#010x}") } else { name.into() };
                    Row::action(label).detail(if held == Some(h) { "current" } else { "" })
                }));
                menu.push(Page::new(WEATHER, "Weather", rows));
            }
            Event::Selected { page: WEATHER, row: 0 } => {
                g.clear_weather();
                say(g, "Weather: natural");
            }
            Event::Selected { page: WEATHER, row } => {
                if let Some(&h) = self.weathers.get(row - 1) {
                    g.set_weather(h)?;
                    let name = menu.page().and_then(|p| p.rows.get(row)).map(|r| r.label.clone()).unwrap_or_default();
                    say(g, &alloc::format!("Weather: {name}"));
                }
            }
            Event::Selected { page: WEAPON_LIST, row } => {
                if let Some(&w) = self.weapons.get(row) {
                    g.player()?.give_weapon(w, MENU_AMMO)?;
                    let name = menu.page().and_then(|p| p.rows.get(row)).map(|r| r.label.clone()).unwrap_or_default();
                    say(g, &alloc::format!("{name}: {MENU_AMMO} rounds"));
                }
            }
            Event::Selected { page: VEHICLE, row } if (VEHICLE_REPAIR..=VEHICLE_BOOST).contains(&row) => {
                let what = with_vehicle(g, |v| match row {
                    VEHICLE_REPAIR => v.repair().map(|_| "Repaired"),
                    VEHICLE_FLIP => v.flip_upright().map(|_| "Flipped upright"),
                    VEHICLE_BOOST => v.boost(BOOST_SPEED).map(|_| "Boost"),
                    _ => Ok(""),
                })?;
                say(g, what);
            }
            Event::Selected { page: VEHICLE, row: VEHICLE_POWER } => {
                let now = power_level(g);
                let at = POWER_LEVELS.iter().position(|l| *l == now).unwrap_or(0);
                let next = POWER_LEVELS[(at + 1) % POWER_LEVELS.len()];
                if next == 0 {
                    g.store().remove(KEEP_POWER);
                } else {
                    g.store().set(KEEP_POWER, next)?;
                }
                let _ = with_vehicle(g, |v| v.set_power_percent(next as f32));
                if let Some(page) = menu.page_mut() {
                    page.set_rows(Self::vehicle_rows(g));
                }
                say(g, &alloc::format!("Power: {}", power_label(next)));
            }
            Event::Toggled { page: VEHICLE, row: VEHICLE_ENGINE, on } => {
                with_vehicle(g, |v| v.set_engine_on(on, true, !on))?;
                say(g, &alloc::format!("Engine: {}", on_off(on)));
            }
            Event::Toggled { page: VEHICLE, row: VEHICLE_INVINCIBLE, on } => {
                keep(g, KEEP_CAR_INDESTRUCTIBLE, on)?;
                let _ = with_vehicle(g, |v| make_indestructible(v, on));
                say(g, &alloc::format!("Indestructible vehicle: {}", on_off(on)));
            }
            Event::Search { page: SPAWN, text } => {
                let rows = self.list(&text);
                if let Some(page) = menu.page_mut() {
                    page.set_rows(rows);
                }
            }
            Event::Selected { page: SPAWN, row } => {
                if let Some(&model) = self.listed.get(row) {
                    g.after(0, move |g| spawn(g, model));
                }
            }
            Event::Selected { page: STORY, row: STORY_RELATIONSHIP } => {
                menu.push(Page::new(RELATIONSHIP, "Relationship status", self.relationship_rows()));
            }
            Event::Selected { page: POLICE, row: POLICE_CRIMINAL } => {
                menu.push(Page::new(CRIMINAL, "Criminal status", self.criminal_rows()));
            }
            Event::Selected { page: RELATIONSHIP, row: 0 } => {
                if let Some(id) = self.relationship_task.take() {
                    g.cancel(id);
                }
                self.fixed_relationship = None;
                g.store().remove(KEEP_RELATIONSHIP);
                let rows = self.relationship_rows();
                if let Some(page) = menu.page_mut() {
                    page.set_rows(rows);
                }
                say(g, "Relationship: natural");
            }
            Event::Selected { page: RELATIONSHIP, row } => {
                if let Some(&level) = RelationshipLevel::ALL.get(row - 1) {
                    if let Some(id) = self.relationship_task.take() {
                        g.cancel(id);
                    }
                    g.set_relationship_level(level)?;
                    self.fixed_relationship = Some(level);
                    g.store().set(KEEP_RELATIONSHIP, level.level())?;
                    let rows = self.relationship_rows();
                    if let Some(page) = menu.page_mut() {
                        page.set_rows(rows);
                    }
                    say(g, &alloc::format!("Relationship: {} (fixed)", level.label()));
                }
            }
            Event::Selected { page: CRIMINAL, row: 0 } => {
                if let Some(id) = self.criminal_task.take() {
                    g.cancel(id);
                }
                self.fixed_criminal = None;
                g.store().remove(KEEP_CRIMINAL);
                let rows = self.criminal_rows();
                if let Some(page) = menu.page_mut() {
                    page.set_rows(rows);
                }
                say(g, "Criminal status: natural");
            }
            Event::Selected { page: CRIMINAL, row } => {
                if let Some(&status) = CriminalStatus::ALL.get(row - 1) {
                    if let Some(id) = self.criminal_task.take() {
                        g.cancel(id);
                    }
                    g.set_criminal_status(status)?;
                    self.fixed_criminal = Some(status);
                    g.store().set(KEEP_CRIMINAL, status.level())?;
                    let rows = self.criminal_rows();
                    if let Some(page) = menu.page_mut() {
                        page.set_rows(rows);
                    }
                    say(g, &alloc::format!("Criminal status: {} (fixed)", status.label()));
                }
            }
            Event::Selected { page: CHARACTER, row } if row == CHARACTERS.len() + 4 => {
                let (name, items) = save_nearest_person(g)?;
                say(g, &alloc::format!("Saved as {name} ({items} items)"));
                if let Some(p) = menu.page_mut() {
                    *p = character_page(g);
                }
            }
            Event::Selected { page: CHARACTER, row } if row >= CHARACTERS.len() + 5 => {
                let n = row - (CHARACTERS.len() + 5) + 1;
                let Some((model, list)) = saved_person(g, n) else { return Ok(()) };
                g.after(0, move |g| {
                    g.set_player_model(model)?;
                    let name = alloc::format!("Person {n}");
                    say(g, &alloc::format!("Playing as {name}"));
                    dress(g, &name, Some(list.clone()), true)
                });
            }
            Event::Selected { page: CHARACTER, row } if row == CHARACTERS.len() + 1 && !kept(g, KEEP_PERV_WARNED) => {
                keep(g, KEEP_PERV_WARNED, true)?;
                menu.push(Page::new(PERV, "Type it, perv", perv_rows("")).with_search());
                say(g, "WARNING: perv detected");
            }
            Event::Search { page: PERV, text } => {
                let rows = perv_rows(&text);
                if let Some(p) = menu.page_mut() {
                    p.set_rows(rows);
                }
            }
            Event::Selected { page: PERV, row: 0 } => {
                let typed = menu.page().and_then(|p| p.search.clone()).unwrap_or_default();
                if !perv_typed(&typed) {
                    say(g, "Nice try. Type it. All of it.");
                    return Ok(());
                }
                menu.pop();
                say(g, "Confession accepted. Enjoy the view, perv. This warning won't show again.");
                return self.event(g, menu, Event::Selected { page: CHARACTER, row: CHARACTERS.len() + 1 });
            }
            Event::Selected { page: PERV, row: _ } => {
                menu.pop();
                say(g, "Sure you are. We both know you'll be back.");
            }
            Event::Selected { page: CHARACTER, row } if row == CHARACTERS.len() + 1 => {
                let me = g.player()?;
                let clothes = worn_clothes(g, &*me)?;
                if clothes.is_empty() {
                    say(g, "No clothes to take off");
                    return Ok(());
                }
                if self.clothes_before.is_none() {
                    self.clothes_before = palmetto::appearance::Outfit::of(g, &*me).ok();
                }
                let mut steps = 0;
                let mut tries: Vec<(u32, u32)> = Vec::new();
                g.every(250, move |g| {
                    steps += 1;
                    let me = g.player()?;
                    let left = worn_clothes(g, &*me)?;
                    let tried = |h: u32| tries.iter().find(|(t, _)| *t == h).map_or(0, |(_, n)| *n);
                    let Some((hash, name)) = left.iter().find(|(h, _)| tried(*h) < 3) else {
                        say(g, if left.is_empty() { "Clothes off" } else { "Clothes off (some pieces wouldn't come off)" });
                        return Ok(Flow::Stop);
                    };
                    match tries.iter_mut().find(|(t, _)| t == hash) {
                        Some((_, n)) => *n += 1,
                        None => tries.push((*hash, 1)),
                    }
                    let kind = g.item_info(palmetto::Item::from_hash(*hash)).map_or(0, |i| i.kind);
                    palmetto::log!("clothes: {name} is kind {kind:08x}");
                    if let Err(e) = me.take_off(*hash) {
                        palmetto::log!("clothes: {name}: {e}");
                    } else {
                        palmetto::log!("clothes: took off {name}");
                    }
                    Ok(if steps >= 40 { Flow::Stop } else { Flow::Continue })
                });
            }
            Event::Selected { page: CHARACTER, row } if row == CHARACTERS.len() + 2 => {
                let Some(outfit) = self.clothes_before.take() else {
                    say(g, "Nothing to put back");
                    return Ok(());
                };
                let me = g.player()?;
                let r = outfit.apply(g, &*me, move |g, r| {
                    match &r {
                        Ok(()) => say(g, "Clothes back on"),
                        Err(e) => say(g, &alloc::format!("Couldn't put clothes back: {e}")),
                    }
                    outfit.release(g);
                    Ok(())
                });
                if let Err(e) = r {
                    outfit.release(g);
                    return Err(e);
                }
            }
            Event::Selected { page: CHARACTER, row } if row == CHARACTERS.len() + 3 => {
                let page = self.clothes_page(g)?;
                menu.push(page);
            }
            Event::Selected { page: CLOTHES, row } if row >= self.clothes_named => {
                if let Some(&hash) = self.clothes_listed.get(row) {
                    self.part_selected = Some(hash);
                    menu.push(Page::new(
                        CLOTHES_PART,
                        "Part",
                        alloc::vec![
                            Row::action("Take it off").description("Put clothes back undoes it."),
                            Row::action("Remember as clothing")
                                .description("Take off all clothes takes it off from now on, on everyone wearing it."),
                        ],
                    ));
                }
            }
            Event::Selected { page: CLOTHES_PART, row } => {
                let Some(hash) = self.part_selected else { return Ok(()) };
                let me = g.player()?;
                if row == 0 {
                    if self.clothes_before.is_none() {
                        self.clothes_before = palmetto::appearance::Outfit::of(g, &*me).ok();
                    }
                    me.take_off(hash)?;
                    palmetto::log!("clothes: took off part {hash:08x} (model {:016x})", me.model().map_or(0, |m| m.hash()));
                } else {
                    let mut list = learned_clothing(g);
                    if !list.contains(&hash) {
                        list.push(hash);
                        let text = list.iter().map(|h| alloc::format!("{h:08x}")).collect::<Vec<_>>().join(",");
                        g.store().set("clothing", text)?;
                    }
                    palmetto::log!("clothes: part {hash:08x} remembered as clothing");
                    say(g, "Remembered as clothing");
                }
                menu.pop();
                let page = self.clothes_page(g)?;
                if let Some(p) = menu.page_mut() {
                    *p = page;
                }
            }
            Event::Selected { page: CLOTHES, row } => {
                if let Some(&hash) = self.clothes_listed.get(row) {
                    let me = g.player()?;
                    if self.clothes_before.is_none() {
                        self.clothes_before = palmetto::appearance::Outfit::of(g, &*me).ok();
                    }
                    me.take_off(hash)?;
                    palmetto::log!("clothes: took off part {hash:08x} (model {:016x})", me.model().map_or(0, |m| m.hash()));
                    let page = self.clothes_page(g)?;
                    if let Some(p) = menu.page_mut() {
                        *p = page;
                    }
                }
            }
            Event::Selected { page: CHARACTER, row } => match CHARACTERS.get(row) {
                Some(&(name, model)) => {
                    g.after(0, move |g| {
                        let _ = learn_outfits(g);
                        g.set_player_model(model)?;
                        say(g, &alloc::format!("Playing as {name}"));
                        dress_switched(g, name, model)
                    });
                }
                None => {
                    g.restore_player_model()?;
                    say(g, "Back to yourself");
                }
            },
            Event::Selected { page: PLAYER, row: PLAYER_HEAL } => {
                g.player()?.heal()?;
                say(g, "Healed");
            }
            Event::Toggled { page: PLAYER, row: PLAYER_NOCLIP, on } => {
                if let Some(id) = self.noclip_task.take() {
                    g.cancel(id);
                }
                let me = g.player()?;
                if on {
                    if self.noclip_restore.is_none() {
                        self.noclip_restore = Some((me.is_invincible()?, me.can_ragdoll()?));
                    }
                    me.set_invincible(true)?;
                    me.set_can_ragdoll(false)?;
                    NOCLIP_ON.store(true, core::sync::atomic::Ordering::Relaxed);
                    let mut last = g.now_ms();
                    self.noclip_task = Some(g.every(1, move |g| {
                        let _ = noclip_step(g, &mut last);
                        Ok(Flow::Continue)
                    }));
                } else {
                    NOCLIP_ON.store(false, core::sync::atomic::Ordering::Relaxed);
                    if let Some((invincible, ragdoll)) = self.noclip_restore.take() {
                        me.set_invincible(invincible)?;
                        me.set_can_ragdoll(ragdoll)?;
                    }
                    let _ = me.set_velocity(Vec3::new(0.0, 0.0, 0.0));
                }
                say(g, &alloc::format!("Noclip: {}", on_off(on)));
            }
            Event::Toggled { page: POLICE, row: POLICE_NO_POLICE, on } => {
                keep(g, KEEP_NO_POLICE, on)?;
                police_friendly(g, on);
                if on {
                    let _ = remove_police(g);
                }
                say(g, &alloc::format!("No police: {} (saved)", on_off(on)));
            }
            Event::Selected { page: POLICE, row: POLICE_CLEAR_STARS } => {
                g.player()?.clear_wanted_level()?;
                say(g, "Stars cleared");
            }
            Event::Toggled { page: POLICE, row: POLICE_NEVER_WANTED, on } => {
                g.player()?.never_wanted(on)?;
                keep(g, KEEP_NEVER_WANTED, on)?;
                say(g, &alloc::format!("Never wanted: {} (saved)", on_off(on)));
            }
            Event::Selected { page: PLAYER, row: PLAYER_FILL_WALLET } => {
                let added = fill_wallet(g)?;
                if added == 0 {
                    say(g, "Your wallet is already full ($20,000)");
                } else {
                    say(g, &alloc::format!("Added {}", money_text(added)));
                    g.after(300, |g| {
                        let _ = g.notify(&alloc::format!("Wallet: {}", money_text(g.player()?.cash()?)));
                        Ok(())
                    });
                }
            }
            Event::Toggled { page: PLAYER, row: PLAYER_INFINITE_CASH, on } => {
                keep(g, KEEP_INFINITE_CASH, on)?;
                if on {
                    let _ = fill_wallet(g);
                }
                say(g, &alloc::format!("Infinite cash: {} (saved)", on_off(on)));
            }
            Event::Selected { page: POLICE, row: POLICE_CLEAN_RECORD } => {
                let me = g.player()?;
                me.clear_wanted_level()?;
                let status = CriminalStatus::Professional;
                g.set_criminal_status(status)?;
                if let Some(id) = self.criminal_task.take() {
                    g.cancel(id);
                }
                self.fixed_criminal = Some(status);
                g.store().set(KEEP_CRIMINAL, status.level())?;
                if let Some(p) = menu.page_mut() {
                    *p = self.police_page(g);
                }
                say(g, "Criminal record cleaned: no stars, Professional (fixed, saved)");
            }
            Event::Toggled { page: PLAYER, row, on } => {
                let me = g.player()?;
                let Some(&(_, key)) = KEPT_TOGGLES.iter().find(|(r, _)| *r == row) else {
                    return Ok(());
                };
                let what = set_player_toggle(&me, row, on)?;
                keep(g, key, on)?;
                say(g, &alloc::format!("{what}: {} (saved)", on_off(on)));
            }
            _ => {}
        }
        Ok(())
    }
}

enum Choice {
    Hash(Model),
    Name(String),
}

fn parse_hash(v: &str) -> Option<Model> {
    let v = v.trim();
    match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(&hex.replace('_', ""), 16).ok(),
        None => v.parse::<u64>().ok(),
    }
    .map(Model::from_hash)
}

fn nearest_vehicle_model(g: &Game<'_>) -> Result<Model> {
    match g.nearest_vehicle(COPY_RADIUS_M) {
        Ok(v) => v.model(),
        Err(Error::NotFound) => vehicle::CHEAT_TABLE
            .into_iter()
            .find(|&m| g.request_model(m).is_ok())
            .ok_or(Error::NotFound),
        Err(e) => Err(e),
    }
}
