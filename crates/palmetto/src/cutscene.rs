use palmetto_rt::engine;

use crate::{Game, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cutscene {
    pub name_hash: u32,
    pub time: f32,
    pub duration: f32,
    pub skippable: bool,
}

impl Game<'_> {
    pub fn cutscene_active(&self) -> bool {
        engine::cutscene_camera_active() || engine::anim_scenes().iter().any(engine::is_cutscene)
    }

    pub fn cutscenes(&self) -> alloc::vec::Vec<Cutscene> {
        engine::anim_scenes()
            .iter()
            .filter(|s| engine::is_cutscene(s))
            .map(|s| Cutscene {
                name_hash: s.name_hash,
                time: s.time,
                duration: s.duration,
                skippable: s.can_skip,
            })
            .collect()
    }

    pub fn skip_cutscene(&self) -> Result<bool> {
        let n = engine::skip_cutscenes(false);
        if n > 0 {
            crate::log!("skipped {n} cutscene(s)");
        }
        Ok(n > 0)
    }
}
