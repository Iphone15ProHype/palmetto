#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod appearance;
pub mod audio;
pub mod camera;
pub mod catalog;
pub mod commands;
pub mod console;
pub mod controls;
mod cutscene;
mod entity;
mod error;
pub mod events;
pub mod files;
pub mod fire;
mod game;
mod groups;
pub mod hot;
mod hud;
mod ids;
pub mod interior;
pub mod items;
pub mod menu;
pub mod ped_state;
mod player_ped;
pub mod query;
pub mod profile;
mod particles;
mod prompt;
mod registry;
mod runtime;
pub mod scaleform;
pub mod schedule;
pub mod scripts;
pub mod stats;
pub mod storage;
pub mod story;
mod tasks;
pub mod textures;
mod spawn;
mod streaming;
mod vehicle_style;
mod vehicles;
pub mod weapons;
pub mod world;

pub use camera::{Camera, CameraView, Ease};
pub use catalog::{VehicleModel, WeaponModel};
pub use cutscene::Cutscene;
pub use entity::{Entity, EntityKind, Object, PoolStats, ScriptHandle};
pub use vehicle_style::{VehicleCustomItem, VehiclePart, Wheel};
pub use error::{Error, Result};
pub use particles::{EffectOptions, LoopedEffect, ParticleEffect};
pub use events::{Args, GameEvent, ModEvent, RemovedEntity, Value, Zone};
pub use files::{DataFile, DataFileKind};
pub use fire::Fire;
pub use game::{Game, Ped, Player, Vehicle};
pub use hud::{Blip, BlipInfo, BlipType, Subtitle};
pub use ids::{vehicle, Model, Weapon};
pub use interior::Interior;
pub use items::{Item, ItemInfo};
pub use menu::{Menu, MenuHandler, Page, Row};
pub use ped_state::{DamageType, DeathState};
pub use registry::{Mod, ModInfo};
pub use scaleform::{GameMovie, Movie, MovieArg, MovieValue};
pub use schedule::{Flow, Sequence, TaskId};
pub use scripts::Script;
pub use groups::{Formation, Relationship, RelationshipGroup, Squad};
pub use tasks::{DrivingStyle, Gait, Task, TaskKind, TaskSequence, TaskStatus};
pub use streaming::{Asset, AssetKind};
pub use storage::{Settings, Store};
pub use story::{CriminalStatus, RelationshipLevel};
pub use vehicles::{Door, Seat};
pub use palmetto_rt::hash;
pub use palmetto_rt::hooks;
pub use palmetto_rt::keys::{Chord, Key};
pub use palmetto_rt::math::{heading_of, look_direction, Rotation, Vec3};
pub use world::{weather, Date, WeatherState};

pub mod host {
    pub use palmetto_rt::sys::Mutex;
    pub use palmetto_rt::win32::*;
}

#[macro_export]
macro_rules! log {
    ($($t:tt)*) => { $crate::__private::rt::log::write_fmt(::core::format_args!($($t)*)) };
}

#[doc(hidden)]
pub mod __private {
    pub use crate::runtime::{dispatch, queue_action, unload};
    pub use palmetto_rt as rt;

    pub fn on_panic(info: &core::panic::PanicInfo) -> ! {
        rt::log::fatal(info);
        rt::sys::abort()
    }
}

#[macro_export]
macro_rules! register {
    ($register:expr $(,)?) => {
        #[unsafe(no_mangle)]
        #[used]
        pub static mut PALMETTO_LINK: $crate::__private::rt::layout::Link = $crate::__private::rt::layout::Link::unlinked();

        extern "C" fn __palmetto_dispatch() {
            let register: fn(&mut $crate::Mod) = $register;
            unsafe { $crate::__private::dispatch(::core::ptr::addr_of!(PALMETTO_LINK), register, env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")) }
        }

        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        ::core::arch::global_asm!(
            ".globl palmetto_input_hook",
            ".p2align 4",
            "palmetto_input_hook:",
            ".seh_proc palmetto_input_hook",
            "push rcx",
            ".seh_pushreg rcx",
            "push rdx",
            ".seh_pushreg rdx",
            "push r8",
            ".seh_pushreg r8",
            "push r9",
            ".seh_pushreg r9",
            "sub rsp, 0x68",
            ".seh_stackalloc 0x68",
            ".seh_endprologue",
            "movdqu [rsp + 0x20], xmm0",
            "movdqu [rsp + 0x30], xmm1",
            "movdqu [rsp + 0x40], xmm2",
            "movdqu [rsp + 0x50], xmm3",
            "call {dispatch}",
            "movdqu xmm0, [rsp + 0x20]",
            "movdqu xmm1, [rsp + 0x30]",
            "movdqu xmm2, [rsp + 0x40]",
            "movdqu xmm3, [rsp + 0x50]",
            "add rsp, 0x68",
            "pop r9",
            "pop r8",
            "pop rdx",
            "pop rcx",
            "jmp qword ptr [rip + {link} + {resume}]",
            ".seh_endproc",
            ".pushsection .drectve,\"yni\"",
            ".ascii \" /EXPORT:palmetto_input_hook\"",
            ".popsection",
            dispatch = sym __palmetto_dispatch,
            link = sym PALMETTO_LINK,
            resume = const $crate::__private::rt::layout::link_offsets::HOOK_RESUME,
        );

        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn palmetto_queue_action(name: *const u8, len: usize) -> i32 {
            $crate::__private::queue_action(unsafe { ::core::slice::from_raw_parts(name, len) })
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn palmetto_unload() -> i32 {
            $crate::__private::unload()
        }

        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        ::core::arch::global_asm!(
            ".globl __chkstk",
            "__chkstk:",
            "push rcx",
            "push rax",
            "cmp rax, 0x1000",
            "lea rcx, [rsp + 24]",
            "jb 2f",
            "1:",
            "sub rcx, 0x1000",
            "test [rcx], rcx",
            "sub rax, 0x1000",
            "cmp rax, 0x1000",
            "ja 1b",
            "2:",
            "sub rcx, rax",
            "test [rcx], rcx",
            "pop rax",
            "pop rcx",
            "ret",
        );

        #[cfg(target_os = "windows")]
        #[global_allocator]
        static __PALMETTO_HEAP: $crate::__private::rt::sys::GameHeap = $crate::__private::rt::sys::GameHeap;

        #[cfg(target_os = "windows")]
        #[panic_handler]
        fn __palmetto_panic(info: &::core::panic::PanicInfo) -> ! {
            $crate::__private::on_panic(info)
        }

        #[cfg(target_os = "windows")]
        #[unsafe(no_mangle)]
        #[used]
        pub static _fltused: i32 = 0;

        #[cfg(target_os = "windows")]
        const _: () = {
            use ::core::ffi::c_void;
            use $crate::__private::rt::sys;
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn memcpy(d: *mut c_void, s: *const c_void, n: usize) -> *mut c_void {
                sys::memcpy(d, s, n)
            }
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn memmove(d: *mut c_void, s: *const c_void, n: usize) -> *mut c_void {
                sys::memmove(d, s, n)
            }
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn memset(d: *mut c_void, c: i32, n: usize) -> *mut c_void {
                sys::memset(d, c, n)
            }
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> i32 {
                sys::memcmp(a, b, n)
            }
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn bcmp(a: *const c_void, b: *const c_void, n: usize) -> i32 {
                sys::memcmp(a, b, n)
            }
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn __CxxFrameHandler3(r: *mut c_void, f: *mut c_void, c: *mut c_void, d: *mut c_void) -> i32 {
                sys::cxx_frame_handler3(r, f, c, d)
            }
        };
    };
}
