use alloc::vec::Vec;

use palmetto_rt::engine::{fire as raw, Pool};
use palmetto_rt::math::Vec3;

use crate::{Entity, EntityKind, Error, Game, Ped, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fire {
    slot: u8,
    position: Vec3,
    duration: f32,
    elapsed: f32,
    attached: bool,
}

impl Fire {
    pub fn position(&self) -> Vec3 {
        self.position
    }

    pub fn duration(&self) -> f32 {
        self.duration
    }

    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    pub fn remaining(&self) -> f32 {
        (self.duration - self.elapsed).max(0.0)
    }

    pub fn is_attached(&self) -> bool {
        self.attached
    }

    pub fn slot(&self) -> u8 {
        self.slot
    }
}

fn check_pos(p: Vec3) -> Result<()> {
    if !p.is_finite() {
        Err(Error::InvalidArgument("the position must be finite"))
    } else {
        Ok(())
    }
}

fn check_radius(radius: f32) -> Result<()> {
    if !radius.is_finite() || radius < 0.0 {
        Err(Error::InvalidArgument("the radius must be finite and >= 0"))
    } else {
        Ok(())
    }
}

impl Game<'_> {
    pub fn start_fire(&self, at: Vec3) -> Result<()> {
        check_pos(at)?;
        unsafe { raw::start_world(at) };
        Ok(())
    }

    pub fn fires(&self) -> Vec<Fire> {
        unsafe { raw::active_slots() }
            .into_iter()
            .map(|s| Fire {
                slot: s.index,
                position: s.position,
                duration: s.duration,
                elapsed: s.elapsed,
                attached: s.attached,
            })
            .collect()
    }

    pub fn fire_count_in_range(&self, center: Vec3, radius: f32) -> Result<usize> {
        check_pos(center)?;
        check_radius(radius)?;
        Ok(unsafe { raw::count_in_range(center, radius) })
    }

    pub fn closest_fire(&self, center: Vec3, radius: f32) -> Result<Option<Vec3>> {
        check_pos(center)?;
        check_radius(radius)?;
        Ok(unsafe { raw::closest(center, radius) })
    }

    pub fn extinguish_fires_in_range(&self, center: Vec3, radius: f32) -> Result<usize> {
        check_pos(center)?;
        check_radius(radius)?;
        Ok(unsafe { raw::extinguish_in_range(center, radius) })
    }

    pub fn extinguish_fire(&self, fire: Fire) -> bool {
        unsafe { raw::extinguish_slot(fire.slot as usize) }
    }

    pub fn extinguish_all_fires(&self) -> usize {
        unsafe { raw::extinguish_all() }
    }
}

impl Ped<'_> {
    pub fn start_fire(&self) -> Result<()> {
        let h = self.handle()?;
        unsafe { raw::start_ped(h) };
        Ok(())
    }
}

impl Entity<'_> {
    pub fn is_on_fire(&self) -> Result<bool> {
        let ptr = self.live()?;
        if self.kind() != EntityKind::Ped {
            return Ok(false);
        }
        let Some(h) = Pool::Peds.raw_handle_of(ptr) else {
            return Err(Error::EntityGone);
        };
        Ok(unsafe { raw::is_handle_on_fire(h) })
    }

    pub fn extinguish(&self) -> Result<bool> {
        let ptr = self.live()?;
        if self.kind() != EntityKind::Ped {
            return Ok(false);
        }
        let Some(h) = Pool::Peds.raw_handle_of(ptr) else {
            return Err(Error::EntityGone);
        };
        Ok(unsafe { raw::extinguish_handle(h) } > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fire_remaining_clamps_at_zero() {
        let f = Fire {
            slot: 0,
            position: Vec3::ZERO,
            duration: 10.0,
            elapsed: 12.5,
            attached: false,
        };
        assert_eq!(f.remaining(), 0.0);
    }

    #[test]
    fn validation_rejects_bad_inputs() {
        assert!(check_pos(Vec3::new(f32::NAN, 0.0, 0.0)).is_err());
        assert!(check_pos(Vec3::new(0.0, f32::INFINITY, 0.0)).is_err());
        assert!(check_radius(-1.0).is_err());
        assert!(check_radius(f32::NAN).is_err());
        assert!(check_radius(0.0).is_ok());
    }
}
