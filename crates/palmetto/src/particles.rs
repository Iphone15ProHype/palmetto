use alloc::vec::Vec;

use palmetto_rt::engine;
use palmetto_rt::hash::joaat;
use palmetto_rt::math::Vec3;

use crate::{Entity, Error, Game, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParticleEffect(u32);

impl ParticleEffect {
    pub const fn from_hash(hash: u32) -> Self {
        Self(hash)
    }
    pub const fn from_name(name: &str) -> Self {
        Self(joaat(name))
    }
    pub const fn hash(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LoopedEffect(u32);

impl LoopedEffect {
    pub const fn id(self) -> u32 {
        self.0
    }
    pub const fn from_id(id: u32) -> Option<Self> {
        if id == 0 {
            None
        } else {
            Some(Self(id))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectOptions {
    pub rotation: Vec3,
    pub scale: f32,
    pub colour: Option<[f32; 4]>,
}

impl Default for EffectOptions {
    fn default() -> Self {
        Self {
            rotation: Vec3::new(0.0, 0.0, 0.0),
            scale: 1.0,
            colour: None,
        }
    }
}

fn validate_options(pos: Vec3, options: EffectOptions) -> Result<()> {
    if !pos.is_finite() || !options.rotation.is_finite() || !options.scale.is_finite() {
        return Err(Error::InvalidArgument("position, rotation and scale must be finite"));
    }
    if options.scale < 0.0 {
        return Err(Error::InvalidArgument("scale must be non-negative"));
    }
    if let Some(c) = options.colour {
        if !c.iter().all(|v| v.is_finite()) {
            return Err(Error::InvalidArgument("colour channels must be finite"));
        }
    }
    Ok(())
}

impl Game<'_> {
    pub fn particle_effects(&self) -> Vec<ParticleEffect> {
        let mut v: Vec<ParticleEffect> = engine::particle_effects().into_iter().map(|(_, h)| ParticleEffect(h)).collect();
        v.sort_by_key(|e| e.0);
        v.dedup();
        v
    }

    pub fn is_particle_effect_loaded(&self, effect: ParticleEffect) -> bool {
        engine::particle_effects().iter().any(|&(_, h)| h == effect.0)
    }

    pub fn play_particle_effect(&self, effect: ParticleEffect, at: Vec3, options: EffectOptions) -> Result<()> {
        validate_options(at, options)?;
        if !self.is_particle_effect_loaded(effect) {
            return Err(Error::NotFound);
        }
        unsafe { engine::trigger_particle_effect(effect.0, 0, -1, at, options.rotation, options.scale, options.colour) };
        Ok(())
    }

    pub fn play_particle_effect_on(&self, effect: ParticleEffect, entity: &Entity<'_>, offset: Vec3, options: EffectOptions) -> Result<()> {
        validate_options(offset, options)?;
        if !self.is_particle_effect_loaded(effect) {
            return Err(Error::NotFound);
        }
        let ptr = entity.live()?;
        if !unsafe { engine::trigger_particle_effect(effect.0, ptr, -1, offset, options.rotation, options.scale, options.colour) } {
            return Err(Error::Refused("entity is not ready for particle effects"));
        }
        Ok(())
    }

    pub fn start_looped_effect(&self, effect: ParticleEffect, at: Vec3, options: EffectOptions) -> Result<LoopedEffect> {
        validate_options(at, options)?;
        if !self.is_particle_effect_loaded(effect) {
            return Err(Error::NotFound);
        }
        let id = unsafe { engine::start_looped_particle_effect(effect.0, 0, -1, at, options.rotation, options.scale) };
        let Some(handle) = LoopedEffect::from_id(id) else {
            return Err(Error::Refused("looped particle effect"));
        };
        if let Some([r, g, b, a]) = options.colour {
            engine::set_looped_particle_colour(id, [r, g, b]);
            engine::set_looped_particle_alpha(id, a);
        }
        Ok(handle)
    }

    pub fn start_looped_effect_on(
        &self,
        effect: ParticleEffect,
        entity: &Entity<'_>,
        offset: Vec3,
        options: EffectOptions,
    ) -> Result<LoopedEffect> {
        validate_options(offset, options)?;
        if !self.is_particle_effect_loaded(effect) {
            return Err(Error::NotFound);
        }
        let ptr = entity.live()?;
        let id = unsafe { engine::start_looped_particle_effect(effect.0, ptr, -1, offset, options.rotation, options.scale) };
        let Some(handle) = LoopedEffect::from_id(id) else {
            return Err(Error::Refused("looped particle effect"));
        };
        if let Some([r, g, b, a]) = options.colour {
            engine::set_looped_particle_colour(id, [r, g, b]);
            engine::set_looped_particle_alpha(id, a);
        }
        Ok(handle)
    }

    pub fn is_looped_effect_active(&self, handle: LoopedEffect) -> bool {
        engine::is_looped_particle_active(handle.0)
    }

    pub fn set_looped_effect_colour(&self, handle: LoopedEffect, r: f32, g: f32, b: f32) -> Result<()> {
        if !r.is_finite() || !g.is_finite() || !b.is_finite() {
            return Err(Error::InvalidArgument("colour channels must be finite"));
        }
        if !self.is_looped_effect_active(handle) {
            return Err(Error::NotFound);
        }
        engine::set_looped_particle_colour(handle.0, [r, g, b]);
        Ok(())
    }

    pub fn set_looped_effect_alpha(&self, handle: LoopedEffect, alpha: f32) -> Result<()> {
        if !alpha.is_finite() {
            return Err(Error::InvalidArgument("alpha must be finite"));
        }
        if !self.is_looped_effect_active(handle) {
            return Err(Error::NotFound);
        }
        engine::set_looped_particle_alpha(handle.0, alpha);
        Ok(())
    }

    pub fn set_looped_effect_scale(&self, handle: LoopedEffect, scale: f32) -> Result<()> {
        if !scale.is_finite() || scale < 0.0 {
            return Err(Error::InvalidArgument("scale must be finite and non-negative"));
        }
        if !self.is_looped_effect_active(handle) {
            return Err(Error::NotFound);
        }
        engine::set_looped_particle_scale(handle.0, scale);
        Ok(())
    }

    pub fn set_looped_effect_offsets(&self, handle: LoopedEffect, offset: Vec3, rotation: Vec3) -> Result<()> {
        if !offset.is_finite() || !rotation.is_finite() {
            return Err(Error::InvalidArgument("offset and rotation must be finite"));
        }
        if !self.is_looped_effect_active(handle) {
            return Err(Error::NotFound);
        }
        engine::set_looped_particle_offsets(handle.0, offset, rotation);
        Ok(())
    }

    pub fn set_looped_effect_evolution(&self, handle: LoopedEffect, name: &str, value: f32) -> Result<()> {
        if !value.is_finite() {
            return Err(Error::InvalidArgument("evolution value must be finite"));
        }
        if !self.is_looped_effect_active(handle) {
            return Err(Error::NotFound);
        }
        engine::set_looped_particle_evolution(handle.0, joaat(name), value);
        Ok(())
    }

    pub fn stop_looped_effect(&self, handle: LoopedEffect) -> bool {
        engine::stop_looped_particle_effect(handle.0)
    }

    pub fn remove_looped_effect(&self, handle: LoopedEffect) -> bool {
        engine::remove_looped_particle_effect(handle.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_effect_name_and_hash() {
        let e = ParticleEffect::from_name("exp_grd_bzgas_smoke");
        assert_eq!(e.hash(), joaat("exp_grd_bzgas_smoke"));
        assert_eq!(ParticleEffect::from_hash(e.hash()), e);
    }

    #[test]
    fn looped_effect_zero_rejected() {
        assert_eq!(LoopedEffect::from_id(0), None);
        let h = LoopedEffect::from_id(42).unwrap();
        assert_eq!(h.id(), 42);
    }

    #[test]
    fn options_validation() {
        let ok = EffectOptions::default();
        assert!(validate_options(Vec3::new(1.0, 2.0, 3.0), ok).is_ok());

        assert!(validate_options(Vec3::new(f32::NAN, 0.0, 0.0), ok).is_err());
        assert!(validate_options(Vec3::ZERO, EffectOptions { rotation: Vec3::new(0.0, f32::INFINITY, 0.0), ..ok }).is_err());
        assert!(validate_options(Vec3::ZERO, EffectOptions { scale: -1.0, ..ok }).is_err());
        assert!(validate_options(Vec3::ZERO, EffectOptions { scale: f32::NAN, ..ok }).is_err());
        assert!(validate_options(Vec3::ZERO, EffectOptions { colour: Some([1.0, f32::NAN, 0.0, 1.0]), ..ok }).is_err());
        assert!(validate_options(Vec3::ZERO, EffectOptions { colour: Some([1.0, 0.5, 0.0, 0.8]), ..ok }).is_ok());
    }
}
