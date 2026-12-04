use alloc::vec::Vec;

use palmetto_rt::engine::{self, Pool};
use palmetto_rt::layout::game::archetype;
use palmetto_rt::math::Vec3;
use palmetto_rt::sys;

use crate::{Entity, EntityKind, Error, Game, Model, Object, Ped, Result};

static SPAWNED: sys::Mutex<Vec<(usize, u32)>> = sys::Mutex::new(Vec::new());

fn mark_spawned(ptr: usize, slot: u32) {
    let mut s = SPAWNED.lock();
    s.retain(|&(p, sl)| Pool::Peds.slot_of(p) == Some(sl) || Pool::Objects.slot_of(p) == Some(sl));
    s.push((ptr, slot));
}

pub(crate) fn take_spawned(ptr: usize, slot: u32) -> bool {
    let mut s = SPAWNED.lock();
    match s.iter().position(|&e| e == (ptr, slot)) {
        Some(i) => {
            s.swap_remove(i);
            true
        }
        None => false,
    }
}

impl Game<'_> {
    pub fn spawn_ped(&self, model: Model, at: Vec3, heading: f32) -> Result<Ped<'_>> {
        if !at.is_finite() || !heading.is_finite() {
            return Err(Error::InvalidArgument("position and heading must be finite"));
        }
        let info = engine::lookup_model(model.hash()).ok_or(Error::UnknownModel)?;
        if info.kind != archetype::TYPE_PED {
            return Err(Error::WrongModelKind);
        }
        self.ensure_loaded(model, info)?;
        let ptr = engine::create_ped(info.id, at, heading);
        self.spawned(model);
        let ped = Ped::from_ptr(ptr).ok_or(Error::Refused("ped creation"))?;
        mark_spawned(ptr, ped.slot);
        crate::log!("spawned ped {model} at ({:.1}, {:.1}, {:.1})", at.x, at.y, at.z);
        Ok(ped)
    }
}

impl Game<'_> {
    pub fn spawn_object(&self, model: Model, at: Vec3, heading: f32) -> Result<Object<'_>> {
        if !at.is_finite() || !heading.is_finite() {
            return Err(Error::InvalidArgument("position and heading must be finite"));
        }
        let info = engine::lookup_model(model.hash()).ok_or(Error::UnknownModel)?;
        if info.kind == archetype::TYPE_PED || info.kind == archetype::TYPE_VEHICLE {
            return Err(Error::WrongModelKind);
        }
        if !engine::model_loaded(info.id) && engine::object_model_in_use(model.hash()).is_none() {
            return Err(Error::ModelNotLoaded);
        }
        let ptr = engine::create_object(model.hash(), at, heading);
        let obj = Pool::Objects
            .slot_of(ptr)
            .filter(|_| ptr != 0)
            .map(|slot| Object::from_entity(Entity::known(ptr, slot, EntityKind::Object)))
            .ok_or(Error::Refused("object creation"))?;
        mark_spawned(ptr, obj.slot());
        crate::log!("spawned object {model} at ({:.1}, {:.1}, {:.1})", at.x, at.y, at.z);
        Ok(obj)
    }

    pub fn spawn_object_on_ground(&self, model: Model, at: Vec3, heading: f32) -> Result<Object<'_>> {
        let z = engine::ground_z(Vec3::new(at.x, at.y, at.z + 2.0))
            .or_else(|| engine::terrain_height(at.x, at.y))
            .unwrap_or(at.z);
        self.spawn_object(model, Vec3::new(at.x, at.y, z), heading)
    }

    pub fn peds_near(&self, center: Vec3, radius: f32) -> Vec<Ped<'_>> {
        let me = engine::local_ped();
        self.entities_near(EntityKind::Ped, center, radius)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.address() != me)
            .filter_map(|e| e.as_ped())
            .collect()
    }

    pub fn objects_near(&self, center: Vec3, radius: f32) -> Vec<Object<'_>> {
        self.entities_near(EntityKind::Object, center, radius)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|e| e.as_object())
            .collect()
    }
}
