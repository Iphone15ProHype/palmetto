use palmetto_rt::command::{self as raw, Args};
use palmetto_rt::engine;
use palmetto_rt::layout::game as cmd;
use palmetto_rt::layout::Command;
use palmetto_rt::math::{Rotation, Vec3};

use crate::{Entity, Error, Game, Result};

pub mod shake {
    pub const HAND: u32 = palmetto_rt::hash::joaat("HAND_SHAKE");
    pub const DRUNK: u32 = palmetto_rt::hash::joaat("DRUNK_SHAKE");
}

const ROT_ORDER: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraView {
    pub position: Vec3,
    pub rotation: Rotation,
    pub fov: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Camera(i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ease {
    #[default]
    Linear,
    In,
    Out,
    InOut,
}

impl Ease {
    fn graph(self) -> u32 {
        match self {
            Ease::Linear => 0,
            Ease::In => 1,
            Ease::Out => 2,
            Ease::InOut => 3,
        }
    }
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn rot_vec(r: Rotation) -> Vec3 {
    Vec3::new(r.pitch, r.roll, r.yaw)
}

fn vec_rot(v: Vec3) -> Rotation {
    Rotation { pitch: v.x, roll: v.y, yaw: v.z }
}

fn call0(c: &Command, slots: u32) -> raw::Results {
    unsafe { raw::call(c, &Args::new(), slots) }
}

fn rotation_of(c: &Command) -> Rotation {
    let mut a = Args::new();
    a.u32(ROT_ORDER);
    vec_rot(unsafe { raw::call(c, &a, 2) }.vec3())
}

pub use palmetto_rt::math::{look_direction as direction, look_rotation as look_at};

impl Camera {
    pub fn id(self) -> i32 {
        self.0
    }

    fn cam_args(self) -> Args {
        let mut a = Args::new();
        a.i32(self.0);
        a
    }

    fn call(self, c: &Command, build: impl FnOnce(&mut Args), slots: u32) -> Result<raw::Results> {
        if !self.exists() {
            return Err(Error::EntityGone);
        }
        let mut a = self.cam_args();
        build(&mut a);
        Ok(unsafe { raw::call(c, &a, slots) })
    }

    pub fn exists(self) -> bool {
        let mut a = Args::new();
        a.i32(self.0);
        unsafe { raw::call(&cmd::DOES_CAM_EXIST, &a, 1) }.bool()
    }

    pub fn set_position(self, at: Vec3) -> Result<()> {
        if !finite(at) {
            return Err(Error::InvalidArgument("non-finite position"));
        }
        self.call(&cmd::SET_CAM_COORD, |a| { a.vec3(at); }, 0).map(drop)
    }

    pub fn set_rotation(self, r: Rotation) -> Result<()> {
        if !finite(rot_vec(r)) {
            return Err(Error::InvalidArgument("non-finite rotation"));
        }
        self.call(&cmd::SET_CAM_ROT, |a| { a.vec3(rot_vec(r)).u32(ROT_ORDER).bool(false); }, 1).map(drop)
    }

    pub fn look_at(self, from: Vec3, to: Vec3) -> Result<()> {
        self.set_position(from)?;
        self.set_rotation(look_at(from, to))
    }

    pub fn set_look_direction(self, dir: Vec3) -> Result<()> {
        if !finite(dir) || dir.length() < 1e-5 {
            return Err(Error::InvalidArgument("non-finite or zero look direction"));
        }
        self.set_rotation(look_at(Vec3::ZERO, dir))
    }

    pub fn set_fov(self, fov: f32) -> Result<()> {
        if !(1.0..=130.0).contains(&fov) {
            return Err(Error::InvalidArgument("the field of view is 1 to 130 degrees"));
        }
        self.call(&cmd::SET_CAM_FOV, |a| { a.f32(fov); }, 0).map(drop)
    }

    pub fn set_clip(self, near: f32, far: f32) -> Result<()> {
        if !(near.is_finite() && far.is_finite() && near >= 0.01 && far > near) {
            return Err(Error::InvalidArgument("clip distances: 0.01 <= near < far"));
        }
        self.call(&cmd::SET_CAM_NEAR_CLIP, |a| { a.f32(near); }, 0)?;
        self.call(&cmd::SET_CAM_FAR_CLIP, |a| { a.f32(far); }, 0).map(drop)
    }

    pub fn view(self) -> Result<CameraView> {
        let pos = self.call(&cmd::GET_CAM_COORD, |_| {}, 2)?.vec3();
        let rot = self.call(&cmd::GET_CAM_ROT, |a| { a.u32(ROT_ORDER); }, 2)?.vec3();
        let fov = self.call(&cmd::GET_CAM_FOV, |_| {}, 1)?.f32();
        Ok(CameraView { position: pos, rotation: vec_rot(rot), fov })
    }

    pub fn set_view(self, view: CameraView) -> Result<()> {
        if !finite(view.position) || !finite(rot_vec(view.rotation)) || !(1.0..=130.0).contains(&view.fov) {
            return Err(Error::InvalidArgument("non-finite view, or field of view outside 1 to 130"));
        }
        self.call(
            &cmd::SET_CAM_PARAMS,
            |a| {
                a.vec3(view.position).vec3(rot_vec(view.rotation)).f32(view.fov).u32(0).u32(0).u32(0).u32(ROT_ORDER).bool(false).bool(false);
            },
            0,
        )
        .map(drop)
    }

    pub fn point_at(self, target: &Entity<'_>, offset: Vec3) -> Result<()> {
        let h = target.handle()?;
        self.call(&cmd::POINT_CAM_AT_ENTITY, |a| { a.handle(h).vec3(offset).bool(true); }, 0).map(drop)
    }

    pub fn stop_pointing(self) -> Result<()> {
        self.call(&cmd::STOP_CAM_POINTING, |_| {}, 0).map(drop)
    }

    pub fn attach_to(self, target: &Entity<'_>, offset: Vec3) -> Result<()> {
        if !finite(offset) {
            return Err(Error::InvalidArgument("non-finite offset"));
        }
        let h = target.handle()?;
        self.call(&cmd::ATTACH_CAM_TO_ENTITY, |a| { a.handle(h).vec3(offset).bool(true); }, 0).map(drop)
    }

    pub fn detach(self) -> Result<()> {
        self.call(&cmd::DETACH_CAM, |_| {}, 0).map(drop)
    }

    pub fn shake(self, shake: u32, amplitude: f32) -> Result<()> {
        if !(0.0..=10.0).contains(&amplitude) {
            return Err(Error::InvalidArgument("the amplitude is 0 to 10"));
        }
        self.call(&cmd::SHAKE_CAM, |a| { a.u32(shake).f32(amplitude); }, 0).map(drop)
    }

    pub fn stop_shaking(self) -> Result<()> {
        self.call(&cmd::STOP_CAM_SHAKING, |a| { a.bool(true); }, 0).map(drop)
    }

    pub fn far_clip(self) -> Result<f32> {
        Ok(self.call(&cmd::GET_CAM_FAR_CLIP, |_| {}, 1)?.f32())
    }

    pub fn is_shaking(self) -> bool {
        self.call(&cmd::IS_CAM_SHAKING, |_| {}, 1).is_ok_and(|r| r.bool())
    }

    pub fn is_rendering(self) -> bool {
        self.call(&cmd::IS_CAM_RENDERING, |_| {}, 1).is_ok_and(|r| r.bool())
    }

    pub fn is_blending(self) -> bool {
        self.call(&cmd::IS_CAM_INTERPOLATING, |_| {}, 1).is_ok_and(|r| r.bool())
    }

    pub fn destroy(self) {
        if self.is_rendering() {
            engine::cam_stop_rendering(0);
        }
        engine::cam_destroy(self.0);
    }
}

impl Game<'_> {
    pub fn gameplay_camera(&self) -> CameraView {
        CameraView {
            position: call0(&cmd::GET_GAMEPLAY_CAM_COORD, 2).vec3(),
            rotation: rotation_of(&cmd::GET_GAMEPLAY_CAM_ROT),
            fov: call0(&cmd::GET_GAMEPLAY_CAM_FOV, 1).f32(),
        }
    }

    pub fn rendered_camera(&self) -> CameraView {
        CameraView {
            position: call0(&cmd::GET_FINAL_RENDERED_CAM_COORD, 2).vec3(),
            rotation: rotation_of(&cmd::GET_FINAL_RENDERED_CAM_ROT),
            fov: call0(&cmd::GET_FINAL_RENDERED_CAM_FOV, 1).f32(),
        }
    }

    pub fn create_camera(&self, at: Vec3, rotation: Rotation, fov: f32) -> Result<Camera> {
        if !finite(at) || !finite(rot_vec(rotation)) || !(1.0..=130.0).contains(&fov) {
            return Err(Error::InvalidArgument("non-finite view, or field of view outside 1 to 130"));
        }
        let cam = Camera(engine::cam_create(cmd::CAM_DEFAULT_SCRIPTED).ok_or(Error::Refused("no free camera"))?);
        cam.set_position(at)?;
        cam.set_rotation(rotation)?;
        cam.set_fov(fov)?;
        cam.call(&cmd::SET_CAM_ACTIVE, |a| { a.bool(true); }, 0)?;
        Ok(cam)
    }

    pub fn move_camera(&self, cam: &Camera, view: CameraView, ms: u32, ease: Ease) -> Result<()> {
        if ms == 0 {
            return cam.set_view(view);
        }
        let from = if cam.is_rendering() { self.rendered_camera() } else { cam.view()? };
        let copy = self.create_camera(from.position, from.rotation, from.fov.clamp(1.0, 130.0))?;
        if let Err(e) = cam.set_view(view).and_then(|_| self.blend_cameras(&copy, cam, ms, ease)) {
            copy.destroy();
            return Err(e);
        }
        self.after(u64::from(ms) + 250, move |_| {
            copy.destroy();
            Ok(())
        });
        Ok(())
    }

    pub fn blend_cameras(&self, from: &Camera, to: &Camera, ms: u32, ease: Ease) -> Result<()> {
        if !from.exists() {
            return Err(Error::EntityGone);
        }
        let g = ease.graph();
        to.call(&cmd::SET_CAM_ACTIVE_WITH_INTERP, |a| { a.i32(from.0).u32(ms).u32(g).u32(g); }, 0).map(drop)
    }

    pub fn render_cameras(&self, cam: &Camera, blend_ms: u32) -> Result<()> {
        cam.call(&cmd::SET_CAM_ACTIVE, |a| { a.bool(true); }, 0)?;
        if engine::cam_render_state().is_some_and(|s| s <= 1) {
            return Ok(());
        }
        engine::cam_start_rendering(blend_ms).then_some(()).ok_or(Error::NotInGame)
    }

    pub fn stop_rendering_cameras(&self, blend_ms: u32) -> Result<()> {
        if engine::cam_render_state().is_some_and(|s| s >= 2) {
            return Ok(());
        }
        engine::cam_stop_rendering(blend_ms).then_some(()).ok_or(Error::NotInGame)
    }

    pub fn cameras_rendering(&self) -> bool {
        engine::cam_render_state().is_some_and(|s| s != 3)
    }

    pub fn shake_cameras(&self, shake: u32, amplitude: f32) -> Result<()> {
        if !(0.0..=10.0).contains(&amplitude) {
            return Err(Error::InvalidArgument("the amplitude is 0 to 10"));
        }
        let mut a = Args::new();
        a.u32(shake).f32(amplitude);
        unsafe { raw::call(&cmd::SHAKE_SCRIPT_GLOBAL, &a, 0) };
        Ok(())
    }

    pub fn shake_gameplay_camera(&self, shake: u32, amplitude: f32) -> Result<()> {
        if !(0.0..=10.0).contains(&amplitude) {
            return Err(Error::InvalidArgument("the amplitude is 0 to 10"));
        }
        let mut a = Args::new();
        a.u32(shake).f32(amplitude);
        unsafe { raw::call(&cmd::SHAKE_GAMEPLAY_CAM, &a, 0) };
        Ok(())
    }

    pub fn stop_shaking_gameplay_camera(&self) {
        let mut a = Args::new();
        a.bool(true);
        unsafe { raw::call(&cmd::STOP_GAMEPLAY_CAM_SHAKING, &a, 0) };
    }

    pub fn set_gameplay_camera_shake_amplitude(&self, amplitude: f32) -> Result<()> {
        if !(0.0..=10.0).contains(&amplitude) {
            return Err(Error::InvalidArgument("the amplitude is 0 to 10"));
        }
        let mut a = Args::new();
        a.f32(amplitude);
        unsafe { raw::call(&cmd::SET_GAMEPLAY_CAM_SHAKE_AMPLITUDE, &a, 0) };
        Ok(())
    }

    pub fn is_gameplay_camera_shaking(&self) -> bool {
        call0(&cmd::IS_GAMEPLAY_CAM_SHAKING, 1).bool()
    }

    pub fn is_aiming(&self) -> bool {
        call0(&cmd::IS_AIM_CAM_ACTIVE, 1).bool()
    }

    pub fn rendered_clip(&self) -> (f32, f32) {
        (call0(&cmd::GET_FINAL_RENDERED_CAM_NEAR_CLIP, 1).f32(), call0(&cmd::GET_FINAL_RENDERED_CAM_FAR_CLIP, 1).f32())
    }

    pub fn focus_on(&self, target: &Entity<'_>) -> Result<()> {
        let h = target.handle()?;
        let mut a = Args::new();
        a.handle(h);
        self.track_focus(crate::streaming::FOCUS_MAX_MS, || {
            unsafe { raw::call(&cmd::SET_FOCUS_ENTITY, &a, 0) };
        });
        Ok(())
    }

    pub fn is_focus_overridden(&self) -> bool {
        call0(&cmd::IS_FOCUS_OVERRIDDEN, 1).bool()
    }

    pub fn stop_shaking_cameras(&self) {
        let mut a = Args::new();
        a.f32(0.0);
        unsafe { raw::call(&cmd::STOP_SCRIPT_GLOBAL_SHAKING, &a, 0) };
    }
}
