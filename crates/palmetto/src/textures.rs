use alloc::vec::Vec;

use palmetto_rt::engine;
use palmetto_rt::layout::game::{tex_request as tr, texture as tx};

use crate::{Error, Game, Result};

pub const fn hash(name: &str) -> u32 {
    palmetto_rt::hash::joaat(name)
}

pub const MAX_SIZE: u32 = 4096;

pub fn dds_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    if width == 0 || height == 0 || width > MAX_SIZE || height > MAX_SIZE {
        return Err(Error::InvalidArgument("width and height are 1 to 4096"));
    }
    let size = width as usize * height as usize * 4;
    if rgba.len() != size {
        return Err(Error::InvalidArgument("pixels must be width * height * 4 bytes (RGBA)"));
    }
    let mut out = Vec::with_capacity(128 + size);
    let put = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    out.extend_from_slice(b"DDS ");
    put(&mut out, 124);
    put(&mut out, 0x0000_100F);
    put(&mut out, height);
    put(&mut out, width);
    put(&mut out, width * 4);
    put(&mut out, 0);
    put(&mut out, 1);
    for _ in 0..11 {
        put(&mut out, 0);
    }
    put(&mut out, 32);
    put(&mut out, 0x41);
    put(&mut out, 0);
    put(&mut out, 32);
    put(&mut out, 0x0000_00FF);
    put(&mut out, 0x0000_FF00);
    put(&mut out, 0x00FF_0000);
    put(&mut out, 0xFF00_0000);
    put(&mut out, 0x1000);
    for _ in 0..4 {
        put(&mut out, 0);
    }
    debug_assert_eq!(out.len(), 128);
    out.extend_from_slice(rgba);
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureInfo {
    pub hash: u32,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureDict {
    key: u64,
    slot: u32,
}

impl TextureDict {
    pub fn slot(self) -> u32 {
        self.slot
    }

    pub fn key(self) -> u64 {
        self.key
    }

    pub fn is_loaded(self, _: &Game<'_>) -> bool {
        engine::txd_dict(self.slot) != 0
    }

    pub fn textures(self, _: &Game<'_>) -> Vec<TextureInfo> {
        let d = engine::txd_dict(self.slot);
        if d == 0 {
            return Vec::new();
        }
        unsafe {
            engine::txd_entries(d)
                .into_iter()
                .map(|(h, t)| {
                    let (w, ht) = if engine::plausible(t) {
                        (engine::rd::<u16>(t + tx::WIDTH), engine::rd::<u16>(t + tx::HEIGHT))
                    } else {
                        (0, 0)
                    };
                    TextureInfo { hash: h, width: w, height: ht }
                })
                .collect()
        }
    }

    pub fn hold(self, _: &Game<'_>, hold: bool) {
        engine::txd_hold(self.slot, hold);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeTexture {
    id: i32,
    key: u64,
}

impl RuntimeTexture {
    pub fn is_ready(self, _: &Game<'_>) -> bool {
        matches!(engine::texture_request_state(self.id), Some((tr::STATE_READY, _)))
    }

    pub fn failed(self, _: &Game<'_>) -> bool {
        matches!(engine::texture_request_state(self.id), Some((s, _)) if s == 6 || s == 7 || s == tr::STATE_FREE)
    }

    pub fn dict(self, _: &Game<'_>) -> Option<TextureDict> {
        match engine::texture_request_state(self.id) {
            Some((tr::STATE_READY, slot)) => Some(TextureDict { key: self.key, slot: slot & palmetto_rt::layout::game::txd_store::SLOT_MASK }),
            _ => None,
        }
    }

    pub fn release(self, g: &Game<'_>) {
        engine::texture_request_release(self.id);
        g.state().borrow_mut().textures.retain(|(id, _)| *id != self.id);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub fn image_path(dict: TextureDict, texture: u32) -> alloc::string::String {
    alloc::format!("img://{}/{}", dict.key as i64, texture as i32)
}

pub(crate) fn image_spec(state: &crate::game::State) -> alloc::string::String {
    let mut s = alloc::string::String::new();
    for (_, path, r) in &state.images {
        if !s.is_empty() {
            s.push('\n');
        }
        s += &alloc::format!("{path}\t{}\t{}\t{}\t{}", r.x, r.y, r.width, r.height);
    }
    for (page, _, path, r) in &state.page_images {
        if !s.is_empty() {
            s.push('\n');
        }
        let on = state.menu_page == Some(*page);
        s += &alloc::format!("{path}\t{}\t{}\t{}\t{}\t{}", r.x, r.y, r.width, r.height, on as u8);
    }
    s
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Replacement {
    dict: TextureDict,
    index: usize,
    original: usize,
    with: TextureDict,
}

impl Replacement {
    pub fn restore(self, _: &Game<'_>) -> Result<()> {
        let d = engine::txd_dict(self.dict.slot);
        if d != 0 {
            unsafe { engine::txd_set(d, self.index, self.original) };
        }
        engine::txd_hold(self.dict.slot, false);
        engine::txd_hold(self.with.slot, false);
        Ok(())
    }
}

impl Game<'_> {
    pub fn show_image(&self, id: u32, dict: TextureDict, texture: u32, at: ImageRect) -> Result<()> {
        if ![at.x, at.y, at.width, at.height].iter().all(|v| v.is_finite()) || at.width <= 0.0 || at.height <= 0.0 {
            return Err(Error::InvalidArgument("the image needs a finite position and a positive size"));
        }
        let path = image_path(dict, texture);
        let mut st = self.state().borrow_mut();
        st.images.retain(|(i, _, _)| *i != id);
        st.images.push((id, path, at));
        Ok(())
    }

    pub fn hide_image(&self, id: u32) {
        self.state().borrow_mut().images.retain(|(i, _, _)| *i != id);
    }

    pub fn show_page_image(&self, page: u32, id: u32, dict: TextureDict, texture: u32, at: ImageRect) -> Result<()> {
        if ![at.x, at.y, at.width, at.height].iter().all(|v| v.is_finite()) || at.width <= 0.0 || at.height <= 0.0 {
            return Err(Error::InvalidArgument("the image needs a finite position and a positive size"));
        }
        let path = image_path(dict, texture);
        let mut st = self.state().borrow_mut();
        st.page_images.retain(|(_, i, _, _)| *i != id);
        st.page_images.push((page, id, path, at));
        Ok(())
    }

    pub fn hide_page_image(&self, id: u32) {
        self.state().borrow_mut().page_images.retain(|(_, i, _, _)| *i != id);
    }

    pub fn texture_dict(&self, name: &str) -> Option<TextureDict> {
        let key = engine::txd_key(name);
        engine::txd_slot(key).map(|slot| TextureDict { key, slot })
    }

    pub fn create_texture(&self, name: &str, width: u32, height: u32, rgba: &[u8]) -> Result<RuntimeTexture> {
        if name.is_empty() || name.len() > 63 || !name.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::InvalidArgument("the name is 1 to 63 printable characters"));
        }
        if self.texture_dict(name).is_some_and(|d| d.is_loaded(self)) {
            return Err(Error::Refused("a texture dictionary by that name is loaded"));
        }
        let file = dds_rgba(width, height, rgba)?;
        let id = unsafe { engine::texture_request(name, file.as_ptr(), file.len() as u32) }
            .ok_or(Error::Refused("the game did not take the texture"))?;
        self.state().borrow_mut().textures.push((id, file));
        Ok(RuntimeTexture { id, key: engine::txd_key(name) })
    }

    pub fn replace_texture(&self, dict: &str, name: &str, with: &str, with_name: &str) -> Result<Replacement> {
        self.replace_texture_hash(dict, hash(name), with, hash(with_name))
    }

    pub fn replace_texture_hash(&self, dict: &str, texture: u32, with: &str, with_texture: u32) -> Result<Replacement> {
        let (a, b) = (self.texture_dict(dict).ok_or(Error::NotFound)?, self.texture_dict(with).ok_or(Error::NotFound)?);
        let (da, db) = (engine::txd_dict(a.slot), engine::txd_dict(b.slot));
        if da == 0 || db == 0 {
            return Err(Error::Refused("both texture dictionaries must be loaded"));
        }
        let (ea, eb) = unsafe { (engine::txd_entries(da), engine::txd_entries(db)) };
        let index = ea.iter().position(|e| e.0 == texture).ok_or(Error::NotFound)?;
        let src = eb.iter().find(|e| e.1 != 0 && e.0 == with_texture).ok_or(Error::NotFound)?.1;
        engine::txd_hold(a.slot, true);
        engine::txd_hold(b.slot, true);
        let original = unsafe { engine::txd_set(da, index, src) };
        Ok(Replacement { dict: a, index, original, with: b })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dds_header() {
        let px = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let f = dds_rgba(2, 1, &px).unwrap();
        assert_eq!(&f[..4], b"DDS ");
        assert_eq!(f.len(), 128 + 8);
        let u = |o: usize| u32::from_le_bytes([f[o], f[o + 1], f[o + 2], f[o + 3]]);
        assert_eq!((u(4), u(12), u(16), u(20)), (124, 1, 2, 8));
        assert_eq!((u(76), u(80), u(88)), (32, 0x41, 32));
        assert_eq!((u(92), u(96), u(100), u(104)), (0xFF, 0xFF00, 0xFF_0000, 0xFF00_0000));
        assert_eq!(&f[128..], &px);
        assert!(dds_rgba(2, 2, &px).is_err());
        assert!(dds_rgba(0, 1, &[]).is_err());
    }

    #[test]
    fn texture_hash() {
        assert_eq!(hash("QR_CODE"), 0x7EDC_58CB);
    }
}
