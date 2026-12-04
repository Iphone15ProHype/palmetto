use palmetto_rt::command::{self as raw, Args, Handle};
use palmetto_rt::layout::game as cmd;
use palmetto_rt::math::Vec3;

use crate::{Entity, Error, Game, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hits(pub u32);

impl Hits {
    pub const MAP: Hits = Hits(1);
    pub const VEHICLES: Hits = Hits(2);
    pub const PEDS: Hits = Hits(4 | 8);
    pub const OBJECTS: Hits = Hits(16);
    pub const EVERYTHING: Hits = Hits(u32::MAX);
}

impl core::ops::BitOr for Hits {
    type Output = Hits;
    fn bitor(self, o: Hits) -> Hits {
        Hits(self.0 | o.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit<'g> {
    pub position: Vec3,
    pub normal: Vec3,
    pub entity: Option<Entity<'g>>,
}

#[repr(C, align(16))]
struct V4([f32; 4]);

fn check_segment(from: Vec3, to: Vec3) -> Result<()> {
    if !from.is_finite() || !to.is_finite() {
        return Err(Error::InvalidArgument("the ends must be finite"));
    }
    if from.distance(to) > 5000.0 {
        return Err(Error::InvalidArgument("probes are at most 5 km long"));
    }
    Ok(())
}

fn skip_handle(ignore: Option<&Entity<'_>>) -> Result<Handle> {
    match ignore {
        Some(e) => e.handle(),
        None => Ok(Handle::NONE),
    }
}

fn read<'g>(g: &'g Game<'_>, test: i32) -> (i32, Option<RayHit<'g>>) {
    let mut hit = 0u32;
    let (mut end, mut normal) = (V4([0.0; 4]), V4([0.0; 4]));
    let mut ent = Handle::NONE;
    let mut r = Args::new();
    r.i32(test).ptr(&mut hit).ptr(&mut end).ptr(&mut normal).ptr(&mut ent).bool(false);
    let status = unsafe { raw::call(&cmd::GET_SHAPE_TEST_RESULT, &r, 1) }.i32();
    if status != 2 || hit == 0 {
        return (status, None);
    }
    let v = |q: &V4| Vec3::new(q.0[0], q.0[1], q.0[2]);
    let entity = if ent.is_none() { None } else { g.entity_from_handle(ent).ok() };
    (
        status,
        Some(RayHit {
            position: v(&end),
            normal: v(&normal),
            entity,
        }),
    )
}

impl Game<'_> {
    pub fn raycast(&self, from: Vec3, to: Vec3, hits: Hits, ignore: Option<&Entity<'_>>) -> Result<Option<RayHit<'_>>> {
        check_segment(from, to)?;
        let mut a = Args::new();
        a.vec3(from).vec3(to).u32(hits.0).handle(skip_handle(ignore)?).u32(0);
        let test = unsafe { raw::call(&cmd::START_SHAPE_TEST_LOS_PROBE_SYNC, &a, 1) }.i32();
        if test == 0 {
            return Err(Error::Refused("the game has no free shape test"));
        }
        match read(self, test) {
            (2, hit) => Ok(hit),
            _ => Err(Error::Refused("the probe gave no result")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Force {
    Force = 0,
    Impulse = 1,
    ForceNoSpin = 2,
    ImpulseNoSpin = 3,
}

impl<'g> Entity<'g> {
    pub fn activate_physics(&self) -> Result<()> {
        let h = self.handle()?;
        let mut a = Args::new();
        a.handle(h);
        unsafe { raw::call(&cmd::ACTIVATE_PHYSICS, &a, 0) };
        Ok(())
    }

    pub fn apply_force(&self, kind: Force, force: Vec3, offset: Vec3, relative: bool) -> Result<()> {
        if !force.is_finite() || !offset.is_finite() || force.length() > 1.0e6 {
            return Err(Error::InvalidArgument("the force must be finite"));
        }
        let h = self.handle()?;
        let mut a = Args::new();
        a.handle(h).u32(kind as u32).vec3(force).vec3(offset).i32(0).bool(relative).bool(false).bool(relative).bool(false).bool(true);
        unsafe { raw::call(&cmd::APPLY_FORCE_TO_ENTITY, &a, 0) };
        Ok(())
    }
}

impl<'g> Entity<'g> {
    pub fn alpha(&self) -> Result<u8> {
        let mut a = Args::new();
        a.handle(self.handle()?);
        Ok(unsafe { raw::call(&cmd::GET_ENTITY_ALPHA, &a, 1) }.i32().clamp(0, 255) as u8)
    }

    pub fn set_alpha(&self, alpha: u8) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.handle()?).i32(alpha as i32).bool(false);
        unsafe { raw::call(&cmd::SET_ENTITY_ALPHA, &a, 0) };
        Ok(())
    }

    pub fn reset_alpha(&self) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.handle()?);
        unsafe { raw::call(&cmd::RESET_ENTITY_ALPHA, &a, 0) };
        Ok(())
    }
}

impl Game<'_> {
    pub fn water_height(&self, at: Vec3) -> Result<Option<f32>> {
        if !at.is_finite() {
            return Err(Error::InvalidArgument("the point must be finite"));
        }
        let mut h = V4([f32::NAN; 4]);
        let mut a = Args::new();
        a.vec3(at).ptr(&mut h);
        let found = unsafe { raw::call(&cmd::GET_WATER_HEIGHT, &a, 1) }.bool();
        Ok((found && h.0[0].is_finite()).then_some(h.0[0]))
    }
}
