use alloc::vec::Vec;

use palmetto_rt::command::{self as raw, Args, Handle};
use palmetto_rt::engine;
use palmetto_rt::layout::game as g;
use palmetto_rt::math::Vec3;

use crate::schedule::Flow;
use crate::tasks::{Gait, TaskKind};
use crate::{Error, Game, Ped, Result, Seat, TaskId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationshipGroup(u32);

impl RelationshipGroup {
    pub const PLAYER: Self = Self::from_name("PLAYER");

    pub const fn from_name(name: &str) -> Self {
        Self(palmetto_rt::hash::joaat(name))
    }
    pub const fn from_hash(hash: u32) -> Self {
        Self(hash)
    }
    pub const fn hash(self) -> u32 {
        self.0
    }
}

impl core::fmt::Display for RelationshipGroup {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "relationship group {:#010x}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Relationship {
    Companion = 0,
    Respect = 1,
    Like = 2,
    Neutral = 3,
    Dislike = 4,
    Hate = 5,
}

impl Game<'_> {
    pub fn relationship_groups(&self) -> Vec<RelationshipGroup> {
        engine::relationship_groups().into_iter().map(RelationshipGroup).collect()
    }

    pub fn has_relationship_group(&self, group: RelationshipGroup) -> bool {
        engine::relationship_group(group.0) != 0
    }

    fn known(&self, group: RelationshipGroup) -> Result<()> {
        if self.has_relationship_group(group) {
            Ok(())
        } else {
            Err(Error::NotFound)
        }
    }

    pub fn set_relationship(&self, group: RelationshipGroup, other: RelationshipGroup, rel: Relationship) -> Result<()> {
        self.known(group)?;
        self.known(other)?;
        let mut a = Args::new();
        a.u32(rel as u32).u32(group.0).u32(other.0);
        unsafe { raw::call(&g::SET_RELATIONSHIP_BETWEEN_GROUPS, &a, 0) };
        Ok(())
    }

    pub fn set_relationship_both(&self, a: RelationshipGroup, b: RelationshipGroup, rel: Relationship) -> Result<()> {
        self.set_relationship(a, b, rel)?;
        self.set_relationship(b, a, rel)
    }
}

impl Ped<'_> {
    pub fn set_relationship_group(&self, group: RelationshipGroup) -> Result<()> {
        if engine::relationship_group(group.0) == 0 {
            return Err(Error::NotFound);
        }
        let h = self.handle()?;
        for c in [&g::SET_PED_RELATIONSHIP_GROUP, &g::SET_PED_DEFAULT_RELATIONSHIP_GROUP] {
            let mut a = Args::new();
            a.handle(h).u32(group.0);
            unsafe { raw::call(c, &a, 0) };
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formation {
    Line,
    Column,
    Wedge,
    Circle,
}

impl Formation {
    pub fn offset(self, i: usize, n: usize, spacing: f32) -> Vec3 {
        let k = (i + 1) as f32;
        match self {
            Formation::Line => {
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                Vec3::new(side * spacing * ((i / 2) + 1) as f32, 0.0, 0.0)
            }
            Formation::Column => Vec3::new(0.0, -spacing * k, 0.0),
            Formation::Wedge => {
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let row = ((i / 2) + 1) as f32;
                Vec3::new(side * spacing * row, -spacing * row, 0.0)
            }
            Formation::Circle => {
                let n = n.max(1) as f32;
                let a = core::f32::consts::PI + core::f32::consts::TAU * i as f32 / n;
                Vec3::new(sin(a) * spacing, cos(a) * spacing, 0.0)
            }
        }
    }
}

fn sin(x: f32) -> f32 {
    let mut x = x;
    for _ in 0..64 {
        if x > core::f32::consts::PI {
            x -= core::f32::consts::TAU;
        } else if x < -core::f32::consts::PI {
            x += core::f32::consts::TAU;
        } else {
            break;
        }
    }
    let s = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let p = x * (core::f32::consts::PI - x);
    s * 16.0 * p / (5.0 * core::f32::consts::PI * core::f32::consts::PI - 4.0 * p)
}
fn cos(x: f32) -> f32 {
    sin(x + core::f32::consts::FRAC_PI_2)
}

pub struct Squad<'g, 'r> {
    game: &'g Game<'r>,
    leader: Handle,
    members: Vec<Handle>,
    formation: Formation,
    spacing: f32,
    gait: Gait,
    defend: Option<f32>,
}

impl<'g, 'r> Squad<'g, 'r> {
    pub fn member(mut self, ped: &Ped<'_>) -> Result<Self> {
        if self.members.len() >= 15 {
            return Err(Error::InvalidArgument("a squad has at most 15 members"));
        }
        let h = ped.handle()?;
        if h != self.leader && !self.members.contains(&h) {
            self.members.push(h);
        }
        Ok(self)
    }
    pub fn formation(mut self, f: Formation, spacing: f32) -> Self {
        self.formation = f;
        self.spacing = if spacing.is_finite() { spacing.clamp(0.5, 20.0) } else { 2.0 };
        self
    }
    pub fn gait(mut self, gait: Gait) -> Self {
        self.gait = gait;
        self
    }
    pub fn defend(mut self, radius: f32) -> Self {
        self.defend = (radius > 0.0 && radius.is_finite()).then_some(radius);
        self
    }

    pub fn start(self) -> TaskId {
        let Squad {
            game,
            leader,
            mut members,
            formation,
            spacing,
            gait,
            defend,
        } = self;
        let mut last_health: Option<i32> = None;
        let mut fighting_until = 0u64;
        game.every(1000, move |g| {
            let Some(lead) = g.ped_from_handle(leader) else {
                return Ok(Flow::Stop);
            };
            members.retain(|&m| g.ped_from_handle(m).is_some_and(|p| p.is_alive()));
            if members.is_empty() {
                return Ok(Flow::Stop);
            }
            let now = g.now_ms();
            let health = lead.health().ok();
            let hurt = matches!((last_health, health), (Some(a), Some(b)) if b < a);
            last_health = health;
            let lead_pos = lead.position()?;
            let lead_car = unsafe { engine::ped_vehicle(lead.live()?) }.and_then(crate::Vehicle::from_ptr);
            let n = members.len();
            for (i, &m) in members.iter().enumerate() {
                let Some(p) = g.ped_from_handle(m) else { continue };
                let car = unsafe { engine::ped_vehicle(p.live()?) };
                match &lead_car {
                    Some(lc) => {
                        if car != Some(lc.address()) {
                            let enter = p.task_of(TaskKind::ENTER_VEHICLE)?.status(g);
                            let seats = lc.passenger_seats().unwrap_or(0);
                            if !enter.is_active() && (i as u32) < seats {
                                p.enter_vehicle(lc, Seat::Passenger(i as u8), gait, Some(20_000))?;
                            }
                        }
                        continue;
                    }
                    None => {
                        if let Some(c) = car.and_then(crate::Vehicle::from_ptr) {
                            if !p.task_of(TaskKind::LEAVE_VEHICLE)?.status(g).is_active() {
                                p.leave_vehicle(&c)?;
                            }
                            continue;
                        }
                    }
                }
                if let Some(r) = defend {
                    if hurt {
                        p.fight_nearby(lead_pos, r)?;
                        fighting_until = now + 15_000;
                    }
                    if now < fighting_until && p.task_of(TaskKind::FIGHT)?.status(g).is_active() {
                        continue;
                    }
                }
                let follow = p.task_of(TaskKind::FOLLOW)?.status(g);
                let far = p.position()?.distance(lead_pos) > spacing * (n as f32 + 2.0) + 4.0;
                if !follow.is_active() || far {
                    p.follow(&lead.entity(), formation.offset(i, n, spacing), gait, None)?;
                }
            }
            Ok(Flow::Continue)
        })
    }
}

impl<'r> Game<'r> {
    pub fn squad<'g>(&'g self, leader: &Ped<'_>) -> Result<Squad<'g, 'r>> {
        Ok(Squad {
            game: self,
            leader: leader.handle()?,
            members: Vec::new(),
            formation: Formation::Wedge,
            spacing: 2.0,
            gait: Gait::Run,
            defend: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_hashes() {
        assert_eq!(RelationshipGroup::PLAYER.hash(), 0x6F07_83F5);
        assert_eq!(RelationshipGroup::from_name("player"), RelationshipGroup::PLAYER);
    }

    #[test]
    fn formations() {
        let w0 = Formation::Wedge.offset(0, 3, 2.0);
        let w1 = Formation::Wedge.offset(1, 3, 2.0);
        assert_eq!((w0.x, w0.y), (2.0, -2.0));
        assert_eq!((w1.x, w1.y), (-2.0, -2.0));
        assert_eq!(Formation::Column.offset(2, 3, 1.5).y, -4.5);
        assert_eq!(Formation::Line.offset(2, 4, 1.0).x, 2.0);
        for i in 0..6 {
            let c = Formation::Circle.offset(i, 6, 3.0);
            let r = (c.x * c.x + c.y * c.y).sqrt();
            assert!((r - 3.0).abs() < 0.05, "{i}: {r}");
        }
        let behind = Formation::Circle.offset(0, 4, 2.0);
        assert!(behind.y < -1.9 && behind.x.abs() < 0.05);
    }

    #[test]
    fn approx_trig() {
        for k in -20..=20 {
            let x = k as f32 * 0.37;
            assert!((sin(x) - x.sin()).abs() < 0.01, "sin {x}");
            assert!((cos(x) - x.cos()).abs() < 0.01, "cos {x}");
        }
    }
}
