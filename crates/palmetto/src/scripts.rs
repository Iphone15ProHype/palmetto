use alloc::vec::Vec;
use core::marker::PhantomData;

use palmetto_rt::script as raw;

use crate::Game;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Script<'g> {
    t: raw::Thread,
    _game: PhantomData<&'g ()>,
}

impl Script<'_> {
    pub fn name_hash(&self) -> u32 {
        self.t.name_hash
    }

    pub fn id(&self) -> u32 {
        self.t.id
    }

    pub fn run_as<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        unsafe { raw::run_as(&self.t, f) }
    }

    pub fn is_running(&self) -> bool {
        raw::statics_len(&self.t).is_some()
    }

    pub fn statics_len(&self) -> Option<usize> {
        raw::statics_len(&self.t)
    }

    pub fn read_u32(&self, offset: usize) -> Option<u32> {
        raw::read(&self.t, offset)
    }
    pub fn read_i32(&self, offset: usize) -> Option<i32> {
        raw::read(&self.t, offset)
    }
    pub fn read_f32(&self, offset: usize) -> Option<f32> {
        raw::read(&self.t, offset)
    }
    pub fn read_u64(&self, offset: usize) -> Option<u64> {
        raw::read(&self.t, offset)
    }

    pub fn write_u32(&self, offset: usize, v: u32) -> bool {
        raw::write(&self.t, offset, v)
    }
    pub fn write_i32(&self, offset: usize, v: i32) -> bool {
        raw::write(&self.t, offset, v)
    }
    pub fn write_f32(&self, offset: usize, v: f32) -> bool {
        raw::write(&self.t, offset, v)
    }
}

impl Game<'_> {
    pub fn current_script_id(&self) -> Option<u32> {
        unsafe { raw::current() }
    }

    pub fn scripts(&self) -> Vec<Script<'_>> {
        raw::threads()
            .into_iter()
            .map(|t| Script { t, _game: PhantomData })
            .collect()
    }

    pub fn script(&self, name_hash: u32) -> Option<Script<'_>> {
        self.scripts().into_iter().find(|s| s.name_hash() == name_hash)
    }

    pub fn set_always_offer_skip_checkpoint(&self, on: bool) -> crate::Result<bool> {
        match raw::set_always_offer_skip_checkpoint(on) {
            raw::SkipPatchStatus::Applied | raw::SkipPatchStatus::AlreadySet => Ok(true),
            raw::SkipPatchStatus::NotLoaded => Ok(false),
            raw::SkipPatchStatus::Mismatch => Err(crate::Error::Unsupported(
                "skip-checkpoint script bytes did not match this build",
            )),
        }
    }

    pub fn skip_mission(&self) -> crate::Result<bool> {
        match raw::arm_skip_mission() {
            raw::SkipMissionStatus::Armed(code) => {
                self.after(150, move |g| {
                    if raw::disarm_skip_mission(code) {
                        g.after(50, move |_| {
                            raw::restore_skip_mission(code);
                            Ok(())
                        });
                    }
                    Ok(())
                });
                Ok(true)
            }
            raw::SkipMissionStatus::AlreadyArmed => Ok(true),
            raw::SkipMissionStatus::NotInMission => Ok(false),
            raw::SkipMissionStatus::Mismatch => Err(crate::Error::Unsupported(
                "skip-mission script bytes did not match this build",
            )),
        }
    }
}
