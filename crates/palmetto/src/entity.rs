use alloc::vec::Vec;
use core::marker::PhantomData;

use palmetto_rt::engine::{self, Pool};
use palmetto_rt::math::{self, Rotation, Vec3};

use crate::{Error, Game, Model, Ped, Result, Vehicle};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntityKind {
    Ped,
    Vehicle,
    Object,
    Building,
}

impl EntityKind {
    fn pool(self) -> Pool {
        match self {
            EntityKind::Ped => Pool::Peds,
            EntityKind::Vehicle => Pool::Vehicles,
            EntityKind::Object => Pool::Objects,
            EntityKind::Building => Pool::Buildings,
        }
    }

    fn of(pool: Pool) -> Option<Self> {
        match pool {
            Pool::Peds => Some(EntityKind::Ped),
            Pool::Vehicles => Some(EntityKind::Vehicle),
            Pool::Objects => Some(EntityKind::Object),
            Pool::Buildings => Some(EntityKind::Building),
            Pool::VehicleModels => None,
        }
    }

    pub const ALL: [EntityKind; 4] = [EntityKind::Ped, EntityKind::Vehicle, EntityKind::Object, EntityKind::Building];
}

pub use palmetto_rt::command::Handle as ScriptHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolStats {
    pub kind: EntityKind,
    pub count: usize,
    pub capacity: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entity<'g> {
    ptr: usize,
    slot: u32,
    kind: EntityKind,
    _game: PhantomData<&'g ()>,
}

impl<'g> Entity<'g> {
    pub(crate) fn from_ptr(ptr: usize) -> Option<Self> {
        let (pool, slot) = engine::entity_slot(ptr)?;
        Some(Self {
            ptr,
            slot,
            kind: EntityKind::of(pool)?,
            _game: PhantomData,
        })
    }

    pub(crate) fn known(ptr: usize, slot: u32, kind: EntityKind) -> Self {
        Self {
            ptr,
            slot,
            kind,
            _game: PhantomData,
        }
    }

    pub fn kind(&self) -> EntityKind {
        self.kind
    }

    pub fn is_alive(&self) -> bool {
        self.kind.pool().slot_of(self.ptr) == Some(self.slot)
    }

    pub(crate) fn live(&self) -> Result<usize> {
        if self.is_alive() {
            Ok(self.ptr)
        } else {
            Err(Error::EntityGone)
        }
    }

    pub fn address(&self) -> usize {
        self.ptr
    }

    pub fn slot(&self) -> u32 {
        self.slot
    }

    pub fn position(&self) -> Result<Vec3> {
        Ok(unsafe { engine::position(self.live()?) })
    }

    pub fn heading(&self) -> Result<f32> {
        Ok(unsafe { engine::heading(self.live()?) })
    }

    pub fn rotation(&self) -> Result<Rotation> {
        Ok(math::rotation_of(self.basis()?))
    }

    pub fn basis(&self) -> Result<[Vec3; 3]> {
        Ok(unsafe { engine::basis(self.live()?) })
    }

    pub fn velocity(&self) -> Result<Vec3> {
        unsafe { engine::velocity(self.live()?) }.ok_or(Error::Refused("the entity has no physics"))
    }

    pub fn speed(&self) -> Result<f32> {
        Ok(self.velocity()?.length())
    }

    pub fn set_velocity(&self, v: Vec3) -> Result<()> {
        if !v.is_finite() || v.length() > 300.0 {
            return Err(Error::InvalidArgument("the velocity must be finite and at most 300 m/s"));
        }
        if unsafe { engine::set_velocity(self.live()?, v) } {
            Ok(())
        } else {
            Err(Error::Refused("the entity has no physics"))
        }
    }

    pub fn health(&self) -> Result<(f32, f32)> {
        let ptr = self.live()?;
        if self.kind == EntityKind::Building {
            return Err(Error::Refused("buildings have no health"));
        }
        Ok(unsafe { engine::health_and_max(ptr) })
    }

    pub fn model(&self) -> Result<Model> {
        Ok(Model::from_hash(unsafe { engine::model_of(self.live()?) }))
    }

    pub fn distance_to(&self, other: &Entity<'_>) -> Result<f32> {
        Ok(self.position()?.distance(other.position()?))
    }

    pub fn set_position(&self, to: Vec3) -> Result<()> {
        if !to.is_finite() {
            return Err(Error::InvalidArgument("position must be finite"));
        }
        let ptr = self.live()?;
        if unsafe { engine::set_entity_position(ptr, to, true) } {
            Ok(())
        } else {
            Err(Error::Unsupported("moving this kind of entity"))
        }
    }

    pub fn set_heading(&self, heading: f32) -> Result<()> {
        if !heading.is_finite() {
            return Err(Error::InvalidArgument("heading must be finite"));
        }
        let ptr = self.live()?;
        if unsafe { engine::set_entity_heading(ptr, math::wrap_angle(heading)) } {
            Ok(())
        } else {
            Err(Error::Unsupported("turning this kind of entity"))
        }
    }

    pub fn is_ambient(&self) -> Result<bool> {
        let ptr = self.live()?;
        Ok(matches!(self.kind, EntityKind::Ped | EntityKind::Vehicle) && unsafe { engine::is_ambient(ptr) })
    }

    pub fn delete(self) -> Result<()> {
        let ptr = self.live()?;
        let done = match self.kind {
            EntityKind::Vehicle => unsafe { engine::delete_vehicle(ptr) },
            EntityKind::Ped if ptr == engine::local_ped() => return Err(Error::Refused("the player can't be removed")),
            EntityKind::Ped if crate::spawn::take_spawned(ptr, self.slot) => {
                unsafe { engine::delete_ped(ptr) };
                true
            }
            EntityKind::Ped => unsafe { engine::delete_ambient_ped(ptr) },
            EntityKind::Object if crate::spawn::take_spawned(ptr, self.slot) => {
                unsafe { engine::delete_object(ptr) };
                true
            }
            EntityKind::Object => return Err(Error::Refused("only objects this mod spawned can be removed")),
            EntityKind::Building => return Err(Error::Unsupported("removing buildings")),
        };
        if done {
            Ok(())
        } else {
            Err(Error::Refused("a mission or the player needs it"))
        }
    }

    pub fn handle(&self) -> Result<ScriptHandle> {
        let ptr = self.live()?;
        if self.kind == EntityKind::Building {
            return Err(Error::Refused("buildings have no script handle"));
        }
        let h = unsafe { engine::script_handle(ptr) };
        if h[0] == 0 {
            Err(Error::Refused("the entity has no script handle"))
        } else {
            Ok(ScriptHandle(h))
        }
    }

    pub fn interior(&self) -> Result<Option<u32>> {
        let h = self.handle()?;
        let mut a = palmetto_rt::command::Args::new();
        a.handle(h);
        let id = unsafe { palmetto_rt::command::call(&palmetto_rt::layout::game::GET_INTERIOR_FROM_ENTITY, &a, 1) }.u32();
        Ok((id != 0).then_some(id))
    }

    pub fn as_ped(&self) -> Option<Ped<'g>> {
        (self.kind == EntityKind::Ped).then(|| Ped::from_entity(*self))
    }

    pub fn as_vehicle(&self) -> Option<Vehicle<'g>> {
        (self.kind == EntityKind::Vehicle).then(|| Vehicle::from_entity(*self))
    }

    pub fn as_object(&self) -> Option<Object<'g>> {
        (self.kind == EntityKind::Object).then_some(Object(*self))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Object<'g>(Entity<'g>);

impl<'g> core::ops::Deref for Object<'g> {
    type Target = Entity<'g>;
    fn deref(&self) -> &Entity<'g> {
        &self.0
    }
}

impl<'g> Object<'g> {
    pub(crate) fn from_entity(ent: Entity<'g>) -> Self {
        Object(ent)
    }

    pub fn is_pickup(&self) -> Result<bool> {
        Ok(unsafe { engine::is_pickup(self.live()?) })
    }

    pub fn entity(&self) -> Entity<'g> {
        self.0
    }
}

fn all(kind: EntityKind) -> impl Iterator<Item = Entity<'static>> {
    let pool = kind.pool();
    pool.live()
        .into_iter()
        .filter_map(move |p| pool.slot_of(p).map(|slot| Entity::known(p, slot, kind)))
}

fn near(kind: EntityKind, center: Vec3, radius: f32, skip: &[usize]) -> Vec<(f32, Entity<'static>)> {
    let mut v: Vec<(f32, Entity<'static>)> = all(kind)
        .filter(|e| !skip.contains(&e.ptr))
        .map(|e| (unsafe { engine::position(e.ptr) }.distance(center), e))
        .filter(|(d, _)| *d <= radius)
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

fn check_radius(radius: f32) -> Result<()> {
    if radius.is_nan() || radius < 0.0 {
        Err(Error::InvalidArgument("the radius must be >= 0"))
    } else {
        Ok(())
    }
}

impl<'r> Game<'r> {
    pub fn pool_stats(&self) -> Vec<PoolStats> {
        EntityKind::ALL
            .iter()
            .map(|&kind| PoolStats {
                kind,
                count: kind.pool().count(),
                capacity: kind.pool().capacity(),
            })
            .collect()
    }

    pub fn entities(&self, kind: EntityKind) -> Vec<Entity<'_>> {
        all(kind).collect()
    }

    pub fn peds(&self) -> Vec<Ped<'_>> {
        all(EntityKind::Ped).map(Ped::from_entity).collect()
    }

    pub fn vehicles(&self) -> Vec<Vehicle<'_>> {
        all(EntityKind::Vehicle).map(Vehicle::from_entity).collect()
    }

    pub fn objects(&self) -> Vec<Object<'_>> {
        all(EntityKind::Object).map(Object).collect()
    }

    pub fn pickups(&self) -> Vec<Object<'_>> {
        all(EntityKind::Object)
            .filter(|o| unsafe { engine::is_pickup(o.ptr) })
            .map(Object)
            .collect()
    }

    pub fn entities_near(&self, kind: EntityKind, center: Vec3, radius: f32) -> Result<Vec<Entity<'_>>> {
        check_radius(radius)?;
        Ok(near(kind, center, radius, &[]).into_iter().map(|(_, e)| e).collect())
    }

    fn player_and_ride(&self) -> Result<(Vec3, [usize; 2])> {
        let me = self.player()?;
        let ride = me.vehicle()?.map_or(0, |v| v.entity().ptr);
        Ok((me.position()?, [me.entity().ptr, ride]))
    }

    fn around_player(&self, kind: EntityKind, radius: f32) -> Result<Vec<(f32, Entity<'_>)>> {
        check_radius(radius)?;
        let (here, skip) = self.player_and_ride()?;
        Ok(near(kind, here, radius, &skip))
    }

    pub fn nearby_peds(&self, radius: f32) -> Result<Vec<Ped<'_>>> {
        Ok(self
            .around_player(EntityKind::Ped, radius)?
            .into_iter()
            .map(|(_, e)| Ped::from_entity(e))
            .collect())
    }

    pub fn nearby_vehicles(&self, radius: f32) -> Result<Vec<Vehicle<'_>>> {
        Ok(self
            .around_player(EntityKind::Vehicle, radius)?
            .into_iter()
            .map(|(_, e)| Vehicle::from_entity(e))
            .collect())
    }

    pub fn nearby_objects(&self, radius: f32) -> Result<Vec<Object<'_>>> {
        Ok(self
            .around_player(EntityKind::Object, radius)?
            .into_iter()
            .map(|(_, e)| Object(e))
            .collect())
    }

    pub fn closest_ped(&self, radius: f32) -> Result<Ped<'_>> {
        self.nearby_peds(radius)?.into_iter().next().ok_or(Error::NotFound)
    }

    pub fn closest_vehicle(&self, radius: f32) -> Result<Vehicle<'_>> {
        self.nearby_vehicles(radius)?.into_iter().next().ok_or(Error::NotFound)
    }

    pub fn closest_object(&self, radius: f32) -> Result<Object<'_>> {
        self.nearby_objects(radius)?.into_iter().next().ok_or(Error::NotFound)
    }

    pub fn entity_from_handle(&self, handle: ScriptHandle) -> Result<Entity<'_>> {
        if handle.is_none() {
            return Err(Error::InvalidArgument("the handle is empty"));
        }
        Entity::from_ptr(engine::entity_from_script_handle(handle.0)).ok_or(Error::EntityGone)
    }
}
