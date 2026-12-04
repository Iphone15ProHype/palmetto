use alloc::boxed::Box;
use alloc::vec::Vec;

use palmetto_rt::command::{self as raw, Args, Handle};
use palmetto_rt::layout::game as g;
use palmetto_rt::layout::Command;
use palmetto_rt::math::Vec3;

use crate::schedule::Flow;
use crate::{Entity, Error, Game, Ped, Result, Seat, Vehicle};

fn call(c: &Command, a: &Args) {
    unsafe { raw::call(c, a, 0) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gait {
    Walk,
    Run,
    Sprint,
    Blend(f32),
}

impl Gait {
    pub fn blend_ratio(self) -> f32 {
        match self {
            Gait::Walk => 1.0,
            Gait::Run => 2.0,
            Gait::Sprint => 3.0,
            Gait::Blend(r) => r.clamp(0.0, 3.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskStatus {
    Waiting,
    Running,
    Paused,
    Done,
    Other(i32),
}

impl TaskStatus {
    pub fn from_raw(v: i32) -> Self {
        match v {
            0 => Self::Waiting,
            1 => Self::Running,
            2 => Self::Paused,
            7 => Self::Done,
            v => Self::Other(v),
        }
    }
    pub fn is_done(self) -> bool {
        self == Self::Done
    }
    pub fn is_active(self) -> bool {
        matches!(self, Self::Waiting | Self::Running | Self::Paused)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskKind(pub u32);

impl TaskKind {
    pub const GO_TO: Self = Self(172);
    pub const GO_TO_ENTITY: Self = Self(173);
    pub const GO_STRAIGHT_TO: Self = Self(248);
    pub const FOLLOW: Self = Self(79);
    pub const WANDER: Self = Self(251);
    pub const STAND_STILL: Self = Self(41);
    pub const TURN_TO: Self = Self(2);
    pub const FACE: Self = Self(188);
    pub const FLEE: Self = Self(55);
    pub const FIGHT: Self = Self(21);
    pub const ENTER_VEHICLE: Self = Self(15);
    pub const LEAVE_VEHICLE: Self = Self(219);
    pub const SHOOT: Self = Self(199);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
    ped: Handle,
    kind: TaskKind,
}

impl Task {
    pub fn new(ped: Handle, kind: TaskKind) -> Self {
        Self { ped, kind }
    }
    pub fn kind(&self) -> TaskKind {
        self.kind
    }
    pub fn ped_handle(&self) -> Handle {
        self.ped
    }

    pub fn status(&self, _: &Game<'_>) -> TaskStatus {
        task_status(self.ped, self.kind)
    }

    pub fn cancel(&self, _: &Game<'_>) {
        let mut a = Args::new();
        a.handle(self.ped).u32(self.kind.0).bool(false);
        call(&g::CLEAR_SCRIPT_TASK, &a);
    }
}

fn task_status(ped: Handle, kind: TaskKind) -> TaskStatus {
    let mut a = Args::new();
    a.handle(ped).u32(kind.0);
    TaskStatus::from_raw(unsafe { raw::call(&g::GET_SCRIPT_TASK_STATUS, &a, 1) }.i32())
}

const FOLLOW_MAX_MS: i32 = 60_000;

fn finite(v: Vec3) -> Result<Vec3> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(Error::InvalidArgument("positions must be finite"))
    }
}

fn ms(d: Option<u32>) -> Result<i32> {
    match d {
        None => Ok(-1),
        Some(0) => Err(Error::InvalidArgument("a duration must be above 0 ms (None for no limit)")),
        Some(v) => Ok(v.min(i32::MAX as u32) as i32),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrivingStyle(pub u32);

impl DrivingStyle {
    pub const NORMAL: Self = Self(0x0010_4083);
}

impl Ped<'_> {
    fn task(&self, kind: TaskKind) -> Result<Task> {
        Ok(Task { ped: self.handle()?, kind })
    }

    pub fn task_of(&self, kind: TaskKind) -> Result<Task> {
        self.task(kind)
    }

    pub fn go_to(&self, at: Vec3, gait: Gait) -> Result<Task> {
        let mut a = Args::new();
        a.handle(self.handle()?).vec3(finite(at)?).f32(gait.blend_ratio());
        call(&g::TASK_NAV_TO_COORD, &a);
        self.task(TaskKind::GO_TO)
    }

    pub fn go_to_entity(&self, target: &Entity<'_>, gait: Gait) -> Result<Task> {
        let mut a = Args::new();
        a.handle(self.handle()?).handle(target.handle()?).f32(gait.blend_ratio()).i32(0);
        call(&g::TASK_NAV_TO_ENTITY, &a);
        self.task(TaskKind::GO_TO_ENTITY)
    }

    pub fn follow(&self, target: &Entity<'_>, offset: Vec3, gait: Gait, duration: Option<u32>) -> Result<Task> {
        let mut a = Args::new();
        a.handle(self.handle()?)
            .handle(target.handle()?)
            .vec3(finite(offset)?)
            .f32(gait.blend_ratio())
            .i32(duration.map_or(Ok(FOLLOW_MAX_MS), |d| ms(Some(d.min(FOLLOW_MAX_MS as u32))))?)
            .u32(1);
        call(&g::TASK_FOLLOW_OFFSET, &a);
        self.task(TaskKind::FOLLOW)
    }

    pub fn wander(&self) -> Result<Task> {
        let mut a = Args::new();
        a.handle(self.handle()?).f32(-1000.0).u32(0);
        call(&g::TASK_WANDER, &a);
        self.task(TaskKind::WANDER)
    }

    pub fn stand_still(&self, duration: Option<u32>) -> Result<Task> {
        if duration.is_some_and(|d| d > u16::MAX as u32) {
            return Err(Error::InvalidArgument("stand_still lasts at most 65535 ms"));
        }
        let mut a = Args::new();
        a.handle(self.handle()?).i32(ms(duration)?);
        call(&g::TASK_STAND_STILL, &a);
        self.task(TaskKind::STAND_STILL)
    }

    pub fn turn_to(&self, heading: f32, timeout: Option<u32>) -> Result<Task> {
        if !heading.is_finite() {
            return Err(Error::InvalidArgument("heading must be finite"));
        }
        let mut a = Args::new();
        a.handle(self.handle()?).f32(heading).i32(ms(timeout)?);
        call(&g::TASK_ACHIEVE_HEADING, &a);
        self.task(TaskKind::TURN_TO)
    }

    pub fn face(&self, target: &Entity<'_>, duration: Option<u32>) -> Result<Task> {
        let mut a = Args::new();
        a.handle(self.handle()?).handle(target.handle()?).i32(ms(duration)?).u32(0).f32(0.0);
        call(&g::TASK_TURN_TO_FACE_ENTITY, &a);
        self.task(TaskKind::FACE)
    }

    pub fn flee_from(&self, threat: &Entity<'_>) -> Result<Task> {
        let mut a = Args::new();
        a.handle(self.handle()?).handle(threat.handle()?).i32(0).u64(0);
        call(&g::TASK_FLEE_ENTITY, &a);
        self.task(TaskKind::FLEE)
    }

    pub fn flee_from_point(&self, from: Vec3) -> Result<Task> {
        let mut a = Args::new();
        a.handle(self.handle()?).vec3(finite(from)?).i32(0).u64(0);
        call(&g::TASK_FLEE_COORD, &a);
        self.task(TaskKind::FLEE)
    }

    pub fn fight(&self, target: &Ped<'_>) -> Result<Task> {
        let mut a = Args::new();
        a.handle(self.handle()?).handle(target.handle()?).u32(0).i32(0).i32(-1).i32(0);
        call(&g::TASK_COMBAT_PED, &a);
        self.task(TaskKind::FIGHT)
    }

    pub fn fight_nearby(&self, center: Vec3, radius: f32) -> Result<Task> {
        if !(radius > 0.0 && radius.is_finite()) {
            return Err(Error::InvalidArgument("radius must be above 0"));
        }
        let mut a = Args::new();
        a.handle(self.handle()?)
            .vec3(finite(center)?)
            .f32(radius)
            .i32(-1)
            .u32(0)
            .i32(0)
            .i32(0)
            .i32(0);
        call(&g::TASK_COMBAT_AREA, &a);
        self.task(TaskKind::FIGHT)
    }

    pub fn enter_vehicle(&self, vehicle: &Vehicle<'_>, seat: Seat, gait: Gait, timeout: Option<u32>) -> Result<Task> {
        let mut a = Args::new();
        a.handle(self.handle()?)
            .handle(vehicle.handle()?)
            .i32(ms(timeout)?)
            .i32(seat.script_index())
            .f32(gait.blend_ratio())
            .u32(0);
        call(&g::TASK_ENTER_VEHICLE, &a);
        self.task(TaskKind::ENTER_VEHICLE)
    }

    pub fn leave_vehicle(&self, vehicle: &Vehicle<'_>) -> Result<Task> {
        let mut a = Args::new();
        a.handle(self.handle()?).handle(vehicle.handle()?).u32(0).i32(-1);
        call(&g::TASK_LEAVE_VEHICLE, &a);
        self.task(TaskKind::LEAVE_VEHICLE)
    }

    pub fn drive_to(&self, vehicle: &Vehicle<'_>, at: Vec3, speed: f32, style: DrivingStyle, stop_within: f32) -> Result<()> {
        if !(speed > 0.0 && speed.is_finite() && stop_within >= 0.0 && stop_within.is_finite()) {
            return Err(Error::InvalidArgument("speed must be above 0 and stop_within at least 0"));
        }
        let mut a = Args::new();
        a.handle(self.handle()?)
            .handle(vehicle.handle()?)
            .vec3(finite(at)?)
            .f32(speed)
            .u32(style.0)
            .f32(stop_within);
        call(&g::TASK_DRIVE_TO_COORD, &a);
        Ok(())
    }

    pub fn cruise(&self, vehicle: &Vehicle<'_>, speed: f32, style: DrivingStyle) -> Result<()> {
        if !(speed > 0.0 && speed.is_finite()) {
            return Err(Error::InvalidArgument("speed must be above 0"));
        }
        let mut a = Args::new();
        a.handle(self.handle()?)
            .handle(vehicle.handle()?)
            .f32(speed)
            .u32(style.0)
            .bool(false);
        call(&g::TASK_CRUISE, &a);
        Ok(())
    }

    pub fn clear_tasks(&self) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.handle()?).bool(false).u64(0).bool(true).bool(true).bool(false);
        call(&g::CLEAR_PED_TASKS_EX, &a);
        Ok(())
    }
}

type StepFn = Box<dyn FnMut(&Game<'_>, &Ped<'_>) -> Result<Option<Task>>>;
type DoneFn = Box<dyn FnMut(&Game<'_>, &Ped<'_>) -> bool>;

struct Step {
    start: StepFn,
    until: Option<DoneFn>,
    for_ms: Option<u64>,
}

pub struct TaskSequence<'g, 'r> {
    game: &'g Game<'r>,
    ped: Handle,
    steps: Vec<Step>,
    repeat: bool,
    timeout_ms: u64,
}

impl<'g, 'r> TaskSequence<'g, 'r> {
    pub fn then(mut self, f: impl FnMut(&Game<'_>, &Ped<'_>) -> Result<Option<Task>> + 'static) -> Self {
        self.steps.push(Step {
            start: Box::new(f),
            until: None,
            for_ms: None,
        });
        self
    }
    pub fn then_until(
        mut self,
        f: impl FnMut(&Game<'_>, &Ped<'_>) -> Result<Option<Task>> + 'static,
        done: impl FnMut(&Game<'_>, &Ped<'_>) -> bool + 'static,
    ) -> Self {
        self.steps.push(Step {
            start: Box::new(f),
            until: Some(Box::new(done)),
            for_ms: None,
        });
        self
    }
    pub fn then_for(mut self, ms: u64, f: impl FnMut(&Game<'_>, &Ped<'_>) -> Result<Option<Task>> + 'static) -> Self {
        self.steps.push(Step {
            start: Box::new(f),
            until: None,
            for_ms: Some(ms),
        });
        self
    }
    pub fn repeat(mut self, on: bool) -> Self {
        self.repeat = on;
        self
    }
    pub fn step_timeout(mut self, ms: u64) -> Self {
        self.timeout_ms = ms;
        self
    }

    pub fn start(self) -> crate::TaskId {
        let TaskSequence {
            game,
            ped,
            mut steps,
            repeat,
            timeout_ms,
        } = self;
        let mut i = 0usize;
        let mut current: Option<(usize, Option<Task>, u64)> = None;
        game.every(250, move |g| {
            let Some(p) = g.ped_from_handle(ped) else {
                return Ok(Flow::Stop);
            };
            let now = g.now_ms();
            if let Some((k, task, since)) = current {
                let age = now.saturating_sub(since);
                let step = &mut steps[k];
                let task_done = task.map_or(true, |t| age >= 500 && t.status(g).is_done());
                let cond = step.until.as_mut().is_some_and(|c| c(g, &p));
                let timed = step.for_ms.is_some_and(|ms| age >= ms) || (timeout_ms > 0 && age >= timeout_ms);
                if !(task_done || cond || timed) {
                    return Ok(Flow::Continue);
                }
                current = None;
            }
            if i >= steps.len() {
                if repeat && !steps.is_empty() {
                    i = 0;
                } else {
                    return Ok(Flow::Stop);
                }
            }
            let k = i;
            i += 1;
            let task = (steps[k].start)(g, &p)?;
            current = Some((k, task, now));
            Ok(Flow::Continue)
        })
    }
}

impl<'r> Game<'r> {
    pub fn task_sequence<'g>(&'g self, ped: &Ped<'_>) -> Result<TaskSequence<'g, 'r>> {
        Ok(TaskSequence {
            game: self,
            ped: ped.handle()?,
            steps: Vec::new(),
            repeat: false,
            timeout_ms: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_values() {
        assert_eq!(TaskStatus::from_raw(0), TaskStatus::Waiting);
        assert_eq!(TaskStatus::from_raw(1), TaskStatus::Running);
        assert_eq!(TaskStatus::from_raw(2), TaskStatus::Paused);
        assert_eq!(TaskStatus::from_raw(7), TaskStatus::Done);
        assert_eq!(TaskStatus::from_raw(4), TaskStatus::Other(4));
        assert!(TaskStatus::Paused.is_active() && !TaskStatus::Done.is_active());
    }

    #[test]
    fn gaits_and_durations() {
        assert_eq!(Gait::Run.blend_ratio(), 2.0);
        assert_eq!(Gait::Blend(9.0).blend_ratio(), 3.0);
        assert_eq!(ms(None).unwrap(), -1);
        assert_eq!(ms(Some(1500)).unwrap(), 1500);
        assert!(ms(Some(0)).is_err());
        assert_eq!(ms(Some(u32::MAX)).unwrap(), i32::MAX);
    }
}
