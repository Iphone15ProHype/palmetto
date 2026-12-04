use alloc::vec::Vec;

use palmetto_rt::engine;
use palmetto_rt::math::Vec3;

use crate::{Error, Game, Model, Result};

pub const AUTO_HOLD_MS: u64 = 60_000;

struct Hold {
    hash: u64,
    word: u16,
    explicit: bool,
    since: u64,
    loaded_at: u64,
}

#[derive(Default)]
pub(crate) struct Models {
    holds: Vec<Hold>,
    assets: Vec<u32>,
    focus: Option<Focus>,
}

struct Focus {
    until: u64,
    ours: [u8; palmetto_rt::layout::game::FOCUS_STATE_SIZE],
    before: [u8; palmetto_rt::layout::game::FOCUS_STATE_SIZE],
}

impl Focus {
    fn restore(self) {
        if engine::streaming_focus_state() == self.ours {
            engine::restore_streaming_focus(self.before);
            crate::log!("streaming focus given back");
        }
    }
}

pub const FOCUS_MAX_MS: u64 = 5_000;

impl Models {
    pub(crate) fn service(&mut self, now: u64) {
        if self.focus.as_ref().is_some_and(|f| now >= f.until) {
            if let Some(f) = self.focus.take() {
                f.restore();
            }
        }
        self.holds.retain(|h| {
            if !h.explicit && now.saturating_sub(h.since) >= AUTO_HOLD_MS {
                engine::release_model_request(h.word);
                crate::log!("{}: released the automatic request (no spawn used it)", Model::from_hash(h.hash));
                return false;
            }
            true
        });
    }

    fn find(&mut self, hash: u64) -> Option<&mut Hold> {
        self.holds.iter_mut().find(|h| h.hash == hash)
    }

    fn hold(&mut self, model: Model, id: u32, explicit: bool, now: u64) -> Result<()> {
        if let Some(h) = self.find(model.hash()) {
            h.explicit |= explicit;
            return Ok(());
        }
        let word = engine::request_model(id);
        crate::log!("{model}: requested (id {id:#x}, request word {word:#06x})");
        if word & palmetto_rt::layout::game::model_request::INDEX_MASK == 0 {
            return Err(Error::Refused("model request"));
        }
        self.holds.push(Hold {
            hash: model.hash(),
            word,
            explicit,
            since: now,
            loaded_at: 0,
        });
        Ok(())
    }

    fn release(&mut self, hash: u64, only_auto: bool) -> bool {
        let Some(i) = self.holds.iter().position(|h| h.hash == hash && !(only_auto && h.explicit)) else {
            return false;
        };
        let h = self.holds.swap_remove(i);
        engine::release_model_request(h.word);
        true
    }
}

impl Game<'_> {
    fn model_id(&self, model: Model) -> Result<engine::ModelInfo> {
        engine::lookup_model(model.hash()).ok_or(Error::UnknownModel)
    }

    pub fn request_model(&self, model: Model) -> Result<bool> {
        let info = self.model_id(model)?;
        let mut st = self.state.borrow_mut();
        st.models.hold(model, info.id, true, self.now)?;
        let loaded = engine::model_loaded(info.id);
        if loaded {
            if let Some(h) = st.models.find(model.hash()) {
                if h.loaded_at == 0 {
                    h.loaded_at = self.now;
                    crate::log!("{model}: loaded after {} ms", self.now.saturating_sub(h.since));
                }
            }
        }
        Ok(loaded)
    }

    pub fn ped_models(&self) -> Vec<Model> {
        self.models_of_kind(|k| k == palmetto_rt::layout::game::archetype::TYPE_PED)
    }

    pub fn object_models(&self) -> Vec<Model> {
        use palmetto_rt::layout::game::archetype::{TYPE_PED, TYPE_VEHICLE};
        self.models_of_kind(|k| k != TYPE_PED && k != TYPE_VEHICLE)
    }

    fn models_of_kind(&self, keep: impl Fn(u8) -> bool) -> Vec<Model> {
        let mut v: Vec<Model> = engine::all_models().into_iter().filter(|&(_, k)| keep(k)).map(|(h, _)| Model::from_hash(h)).collect();
        v.sort();
        v
    }

    pub fn is_model_loaded(&self, model: Model) -> Result<bool> {
        Ok(engine::model_loaded(self.model_id(model)?.id))
    }

    pub fn release_model(&self, model: Model) -> bool {
        self.state.borrow_mut().models.release(model.hash(), false)
    }

    pub(crate) fn ensure_loaded(&self, model: Model, info: engine::ModelInfo) -> Result<()> {
        if engine::model_loaded(info.id) {
            return Ok(());
        }
        self.state.borrow_mut().models.hold(model, info.id, false, self.now)?;
        Err(Error::ModelStreaming)
    }

    pub(crate) fn spawned(&self, model: Model) {
        self.state.borrow_mut().models.release(model.hash(), true);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Asset {
    kind: AssetKind,
    hash: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AssetKind {
    AnimDict,
    ParticleAsset,
    TextureDict,
}

impl Asset {
    pub fn anim_dict(name: &str) -> Self {
        Self::anim_dict_hash(palmetto_rt::hash::joaat(name))
    }
    pub const fn anim_dict_hash(hash: u32) -> Self {
        Self { kind: AssetKind::AnimDict, hash: hash as u64 }
    }
    pub fn particle_asset(name: &str) -> Self {
        Self::particle_asset_hash(palmetto_rt::hash::joaat(name))
    }
    pub const fn particle_asset_hash(hash: u32) -> Self {
        Self { kind: AssetKind::ParticleAsset, hash: hash as u64 }
    }
    pub const fn texture_dict_hash(hash: u64) -> Self {
        Self { kind: AssetKind::TextureDict, hash }
    }
    pub const fn kind(self) -> AssetKind {
        self.kind
    }
    pub const fn hash(self) -> u64 {
        self.hash
    }

    fn store(self) -> engine::AssetStore {
        store_of(self.kind)
    }

    fn object(self) -> Result<u32> {
        self.store().object(self.hash).ok_or(Error::NotFound)
    }
}

fn store_of(kind: AssetKind) -> engine::AssetStore {
    match kind {
        AssetKind::AnimDict => engine::AssetStore::AnimDicts,
        AssetKind::ParticleAsset => engine::AssetStore::ParticleAssets,
        AssetKind::TextureDict => engine::AssetStore::TextureDicts,
    }
}

impl core::fmt::Display for Asset {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let k = match self.kind {
            AssetKind::AnimDict => "anim dict",
            AssetKind::ParticleAsset => "particle asset",
            AssetKind::TextureDict => "texture dict",
        };
        write!(f, "{k} {:#010x}", self.hash)
    }
}

impl Models {
    fn asset_held(&self, object: u32) -> bool {
        self.assets.contains(&object)
    }
}

impl Game<'_> {
    pub fn asset_exists(&self, asset: Asset) -> bool {
        asset.object().is_ok()
    }

    pub fn assets(&self, kind: AssetKind) -> Vec<Asset> {
        store_of(kind).names().into_iter().map(|hash| Asset { kind, hash }).collect()
    }

    pub fn request_asset(&self, asset: Asset) -> Result<bool> {
        let object = asset.object()?;
        let mut st = self.state.borrow_mut();
        if !st.models.asset_held(object) {
            engine::request_streaming_object(object);
            st.models.assets.push(object);
            crate::log!("{asset}: requested (object {object:#x})");
        }
        Ok(engine::streaming_object_loaded(object))
    }

    pub fn is_asset_loaded(&self, asset: Asset) -> Result<bool> {
        Ok(engine::streaming_object_loaded(asset.object()?))
    }

    pub fn release_asset(&self, asset: Asset) -> bool {
        let Ok(object) = asset.object() else { return false };
        let mut st = self.state.borrow_mut();
        let Some(i) = st.models.assets.iter().position(|&o| o == object) else { return false };
        st.models.assets.swap_remove(i);
        engine::release_streaming_object(object);
        true
    }
}

impl Game<'_> {
    pub(crate) fn track_focus(&self, hold_ms: u64, apply: impl FnOnce()) {
        let mut st = self.state.borrow_mut();
        let before = match st.models.focus.take() {
            Some(f) => f.before,
            None => engine::streaming_focus_state(),
        };
        apply();
        let ours = engine::streaming_focus_state();
        st.models.focus = Some(Focus { until: self.now + hold_ms.min(FOCUS_MAX_MS), ours, before });
    }

    pub fn set_streaming_focus(&self, at: Option<Vec3>, hold_ms: u64) -> Result<()> {
        match at {
            Some(p) if !p.is_finite() => return Err(Error::InvalidArgument("position must be finite")),
            Some(p) => {
                self.track_focus(hold_ms, || engine::set_streaming_focus(p, Vec3::new(0.0, 0.0, 0.0)));
                crate::log!("streaming focus at ({:.1}, {:.1}, {:.1}) for {} ms", p.x, p.y, p.z, hold_ms.min(FOCUS_MAX_MS));
            }
            None => {
                if let Some(f) = self.state.borrow_mut().models.focus.take() {
                    f.restore();
                }
            }
        }
        Ok(())
    }

    pub fn request_collision_at(&self, at: Vec3) -> Result<()> {
        if !at.is_finite() {
            return Err(Error::InvalidArgument("position must be finite"));
        }
        engine::request_collision_at(at);
        Ok(())
    }
}
