use palmetto_rt::command::{self as raw, Args};
use palmetto_rt::layout::game as cmd;
use palmetto_rt::layout::Command;

use crate::Game;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Control(u32);

impl Control {
    pub const fn named(name: &str) -> Control {
        Control(palmetto_rt::hash::joaat(name))
    }
    pub const fn from_hash(hash: u32) -> Control {
        Control(hash)
    }
    pub const fn hash(self) -> u32 {
        self.0
    }
}

#[macro_export]
macro_rules! control {
    ($name:literal) => {{
        const C: $crate::controls::Control = $crate::controls::Control::named($name);
        C
    }};
}

pub const JUMP: Control = Control::named("INPUT_JUMP");
pub const SPRINT: Control = Control::named("INPUT_SPRINT");
pub const ATTACK: Control = Control::named("INPUT_ATTACK");
pub const AIM: Control = Control::named("INPUT_AIM");
pub const RELOAD: Control = Control::named("INPUT_RELOAD");
pub const DUCK: Control = Control::named("INPUT_DUCK");
pub const COVER: Control = Control::named("INPUT_COVER");
pub const ENTER: Control = Control::named("INPUT_ENTER");
pub const CONTEXT: Control = Control::named("INPUT_CONTEXT");
pub const PHONE: Control = Control::named("INPUT_PHONE");
pub const MOVE_LR: Control = Control::named("INPUT_MOVE_LR");
pub const MOVE_UD: Control = Control::named("INPUT_MOVE_UD");
pub const LOOK_LR: Control = Control::named("INPUT_LOOK_LR");
pub const LOOK_UD: Control = Control::named("INPUT_LOOK_UD");
pub const VEH_ACCELERATE: Control = Control::named("INPUT_VEH_ACCELERATE");
pub const FRONTEND_ACCEPT: Control = Control::named("INPUT_FRONTEND_ACCEPT");
pub const FRONTEND_PAUSE: Control = Control::named("INPUT_FRONTEND_PAUSE");

const PAD: i32 = 0;

fn query(c: &Command, control: Control) -> raw::Results {
    let mut a = Args::new();
    a.i32(PAD).u32(control.0);
    unsafe { raw::call(c, &a, 1) }
}

pub(crate) fn held_raw(control: Control) -> bool {
    query(&cmd::IS_CONTROL_PRESSED, control).bool()
}

pub fn pressed(_: &Game<'_>, control: Control) -> bool {
    query(&cmd::IS_CONTROL_PRESSED, control).bool()
}

pub fn released(_: &Game<'_>, control: Control) -> bool {
    query(&cmd::IS_CONTROL_RELEASED, control).bool()
}

pub fn just_pressed(_: &Game<'_>, control: Control) -> bool {
    query(&cmd::IS_CONTROL_JUST_PRESSED, control).bool()
}

pub fn just_released(_: &Game<'_>, control: Control) -> bool {
    query(&cmd::IS_CONTROL_JUST_RELEASED, control).bool()
}

pub fn value(_: &Game<'_>, control: Control) -> f32 {
    query(&cmd::GET_CONTROL_NORMAL, control).f32()
}

pub fn raw_value(_: &Game<'_>, control: Control) -> f32 {
    query(&cmd::GET_CONTROL_UNBOUND_NORMAL, control).f32()
}

pub fn disable(_: &Game<'_>, control: Control) {
    let mut a = Args::new();
    a.i32(PAD).u32(control.0).bool(false);
    unsafe { raw::call(&cmd::DISABLE_CONTROL_ACTION, &a, 0) };
}

pub fn disable_with_related(_: &Game<'_>, control: Control) {
    disable_with_related_raw(control);
}

pub(crate) fn disable_with_related_raw(control: Control) {
    let mut a = Args::new();
    a.i32(PAD).u32(control.0).bool(true);
    unsafe { raw::call(&cmd::DISABLE_CONTROL_ACTION, &a, 0) };
}

pub fn enable(_: &Game<'_>, control: Control) {
    let mut a = Args::new();
    a.i32(PAD).u32(control.0);
    unsafe { raw::call(&cmd::ENABLE_CONTROL_ACTION, &a, 0) };
}
