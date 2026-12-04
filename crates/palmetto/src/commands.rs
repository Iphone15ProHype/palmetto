use palmetto_rt::command as raw;
use palmetto_rt::layout::game as cmd;
use palmetto_rt::layout::Command;
use palmetto_rt::math::Vec3;

pub use palmetto_rt::command::{Args, Results};

use crate::{Error, Game, Model, Ped, Result, ScriptHandle, Vehicle};
#[cfg(doc)]
use crate::Entity;

impl Game<'_> {
    pub unsafe fn call(&self, c: &Command, args: &Args, result_slots: u32) -> Results {
        raw::call(c, args, result_slots)
    }

    pub fn command_handler(&self, hash: u64) -> Option<usize> {
        let mut s = self.state().borrow_mut();
        let idx = s.command_index.get_or_insert_with(|| unsafe { raw::index_running_game() });
        let i = idx.binary_search_by_key(&hash, |e| e.0).ok()?;
        Some(palmetto_rt::link::game_addr(idx[i].1))
    }

    pub fn command_count(&self) -> usize {
        self.command_handler(0);
        self.state().borrow().command_index.as_ref().map_or(0, |v| v.len())
    }

    pub unsafe fn call_by_hash(&self, hash: u64, args: &Args, result_slots: u32) -> Option<Results> {
        let h = self.command_handler(hash)?;
        Some(raw::invoke(h, args, result_slots))
    }

    pub fn ped_from_handle(&self, h: ScriptHandle) -> Option<Ped<'_>> {
        Ped::from_ptr(unsafe { raw::entity_from_handle(h) })
    }

    pub fn vehicle_from_handle(&self, h: ScriptHandle) -> Option<Vehicle<'_>> {
        Vehicle::from_ptr(unsafe { raw::entity_from_handle(h) })
    }
}

fn call0(c: &Command, slots: u32) -> Results {
    unsafe { raw::call(c, &Args::new(), slots) }
}

pub fn game_timer(_: &Game<'_>) -> u32 {
    call0(&cmd::GET_GAME_TIMER, 1).u32()
}

pub fn frame_time(_: &Game<'_>) -> f32 {
    call0(&cmd::GET_FRAME_TIME, 1).f32()
}

pub fn player_ped(_: &Game<'_>) -> ScriptHandle {
    call0(&cmd::PLAYER_PED_ID, 2).handle()
}

pub fn player_vehicle(_: &Game<'_>) -> ScriptHandle {
    call0(&cmd::GET_PLAYER_VEHICLE, 2).handle()
}

pub fn entity_coords(_: &Game<'_>, e: ScriptHandle) -> Vec3 {
    let mut a = Args::new();
    a.handle(e).bool(false);
    unsafe { raw::call(&cmd::GET_ENTITY_COORDS, &a, 2) }.vec3()
}

pub fn entity_health(_: &Game<'_>, e: ScriptHandle) -> i32 {
    let mut a = Args::new();
    a.handle(e);
    unsafe { raw::call(&cmd::GET_ENTITY_HEALTH, &a, 1) }.i32()
}

pub fn clock(_: &Game<'_>) -> (u32, u32) {
    let h = call0(&cmd::GET_CLOCK_HOURS, 1).u32();
    let m = call0(&cmd::GET_CLOCK_MINUTES, 1).u32();
    (h, m)
}

pub fn set_clock(_: &Game<'_>, hour: u32, minute: u32, second: u32) -> Result<()> {
    if hour >= 24 || minute >= 60 || second >= 60 {
        return Err(Error::InvalidArgument("the time is 0:00:00 to 23:59:59"));
    }
    let mut a = Args::new();
    a.u32(hour).u32(minute).u32(second).bool(false);
    unsafe { raw::call(&cmd::SET_CLOCK_TIME, &a, 0) };
    Ok(())
}

fn model_query(c: &Command, m: Model) -> bool {
    let mut a = Args::new();
    a.u64(m.hash());
    unsafe { raw::call(c, &a, 1) }.bool()
}

pub fn is_model_valid(_: &Game<'_>, m: Model) -> bool {
    model_query(&cmd::IS_MODEL_VALID, m)
}

pub fn is_model_a_vehicle(_: &Game<'_>, m: Model) -> bool {
    model_query(&cmd::IS_MODEL_A_VEHICLE, m)
}

pub fn is_model_a_ped(_: &Game<'_>, m: Model) -> bool {
    model_query(&cmd::IS_MODEL_A_PED, m)
}

pub fn distance(_: &Game<'_>, a: Vec3, b: Vec3) -> f32 {
    let mut args = Args::new();
    args.vec3(a).vec3(b);
    unsafe { raw::call(&cmd::VDIST, &args, 1) }.f32()
}

pub fn table() -> &'static [Command] {
    cmd::COMMANDS
}
