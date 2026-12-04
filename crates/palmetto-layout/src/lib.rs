#![cfg_attr(not(test), no_std)]

pub mod game;

pub const LINK_MAGIC: u64 = u64::from_le_bytes(*b"VIPRLNK1");
pub const ABI_VERSION: u32 = 2;
pub const LINK_EXPORT: &str = "PALMETTO_LINK";
pub const HOOK_EXPORT: &str = "palmetto_input_hook";
pub const ACTION_EXPORT: &str = "palmetto_queue_action";
pub const UNLOAD_EXPORT: &str = "palmetto_unload";
pub const HOT_DIR: &str = "hotreload";
pub const CONFIG_SIZE: usize = 4096;
pub const SECTION_NAME: [u8; 8] = *b".palm\0\0\0";

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Link {
    pub magic: u64,
    pub abi: u32,
    pub linked: u32,
    pub game_base: u64,
    pub hook_resume: u64,
    pub payload_rva: u32,
    pub payload_size: u32,
    pub game_timestamp: u32,
    pub mods: u32,
    pub imports: [u64; IMPORT_COUNT],
    pub config: [u8; CONFIG_SIZE],
}

impl Link {
    pub const fn unlinked() -> Self {
        Self {
            magic: LINK_MAGIC,
            abi: ABI_VERSION,
            linked: 0,
            game_base: 0,
            hook_resume: 0,
            payload_rva: 0,
            payload_size: 0,
            game_timestamp: 0,
            mods: 0,
            imports: [0; IMPORT_COUNT],
            config: [0; CONFIG_SIZE],
        }
    }

    pub const fn slot(mods: u32) -> (u16, u16) {
        let count = (mods >> 16) as u16;
        ((mods & 0xFFFF) as u16, if count == 0 { 1 } else { count })
    }
}

pub mod link_offsets {
    pub const MAGIC: usize = 0;
    pub const ABI: usize = 8;
    pub const LINKED: usize = 12;
    pub const GAME_BASE: usize = 16;
    pub const HOOK_RESUME: usize = 24;
    pub const PAYLOAD_RVA: usize = 32;
    pub const PAYLOAD_SIZE: usize = 36;
    pub const GAME_TIMESTAMP: usize = 40;
    pub const MODS: usize = 44;
    pub const IMPORTS: usize = 48;
    pub const CONFIG: usize = IMPORTS + 8 * super::IMPORT_COUNT;
    pub const SIZE: usize = CONFIG + super::CONFIG_SIZE;
}

const _: () = {
    use core::mem::{offset_of, size_of};
    assert!(offset_of!(Link, game_base) == link_offsets::GAME_BASE);
    assert!(offset_of!(Link, hook_resume) == link_offsets::HOOK_RESUME);
    assert!(offset_of!(Link, payload_rva) == link_offsets::PAYLOAD_RVA);
    assert!(offset_of!(Link, game_timestamp) == link_offsets::GAME_TIMESTAMP);
    assert!(offset_of!(Link, mods) == link_offsets::MODS);
    assert!(offset_of!(Link, imports) == link_offsets::IMPORTS);
    assert!(offset_of!(Link, config) == link_offsets::CONFIG);
    assert!(size_of::<Link>() == link_offsets::SIZE);
};

macro_rules! imports {
    ($( $(#[$m:meta])* $idx:ident = $dll:literal ! $name:literal ),* $(,)?) => {
        #[allow(non_camel_case_types)]
        #[repr(usize)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Imp { $( $(#[$m])* $idx ),* }
        pub const IMPORTS: &[(&str, &str)] = &[ $( ($dll, $name) ),* ];
        pub const IMPORT_COUNT: usize = [ $( $dll ),* ].len();
    };
}

imports! {
    MALLOC = "api-ms-win-crt-heap-l1-1-0.dll" ! "malloc",
    FREE = "api-ms-win-crt-heap-l1-1-0.dll" ! "free",
    REALLOC = "api-ms-win-crt-heap-l1-1-0.dll" ! "realloc",
    ABORT = "api-ms-win-crt-runtime-l1-1-0.dll" ! "abort",
    MEMCPY = "VCRUNTIME140.dll" ! "memcpy",
    MEMMOVE = "VCRUNTIME140.dll" ! "memmove",
    MEMSET = "VCRUNTIME140.dll" ! "memset",
    MEMCMP = "VCRUNTIME140.dll" ! "memcmp",
    CXX_FRAME_HANDLER3 = "VCRUNTIME140.dll" ! "__CxxFrameHandler3",
    CREATE_THREAD = "api-ms-win-core-processthreads-l1-1-0.dll" ! "CreateThread",
    GET_CURRENT_THREAD_ID = "api-ms-win-core-processthreads-l1-1-0.dll" ! "GetCurrentThreadId",
    SLEEP = "api-ms-win-core-synch-l1-2-0.dll" ! "Sleep",
    ACQUIRE_SRW_EXCLUSIVE = "api-ms-win-core-synch-l1-1-0.dll" ! "AcquireSRWLockExclusive",
    RELEASE_SRW_EXCLUSIVE = "api-ms-win-core-synch-l1-1-0.dll" ! "ReleaseSRWLockExclusive",
    QPC = "api-ms-win-core-profile-l1-1-0.dll" ! "QueryPerformanceCounter",
    QPF = "api-ms-win-core-profile-l1-1-0.dll" ! "QueryPerformanceFrequency",
    OUTPUT_DEBUG_STRING_A = "api-ms-win-core-debug-l1-1-0.dll" ! "OutputDebugStringA",
    CREATE_FILE_W = "api-ms-win-core-file-l1-1-0.dll" ! "CreateFileW",
    READ_FILE = "api-ms-win-core-file-l1-1-0.dll" ! "ReadFile",
    WRITE_FILE = "api-ms-win-core-file-l1-1-0.dll" ! "WriteFile",
    FLUSH_FILE_BUFFERS = "api-ms-win-core-file-l1-1-0.dll" ! "FlushFileBuffers",
    CLOSE_HANDLE = "api-ms-win-core-handle-l1-1-0.dll" ! "CloseHandle",
    GET_MODULE_FILE_NAME_W = "api-ms-win-core-libraryloader-l1-2-0.dll" ! "GetModuleFileNameW",
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportSlot {
    pub dll: &'static str,
    pub name: &'static str,
    pub rva: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    pub name: &'static str,
    pub rva: u32,
    pub bytes: &'static [u8],
}

impl Site {
    pub const fn placeholder(name: &'static str) -> Self {
        Self { name, rva: 0, bytes: &[] }
    }

    pub const fn is_known(&self) -> bool {
        self.rva != 0 && !self.bytes.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub name: &'static str,
    pub hash: u64,
    pub handler: Site,
    pub id: Site,
}

impl Command {
    pub fn id_matches_hash(&self) -> bool {
        let b = self.id.bytes;
        b.len() == 10 && b[0] == 0x48 && b[1] == 0xb9 && b[2..] == self.hash.to_le_bytes()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VtableSlot {
    pub name: &'static str,
    pub vtable: u32,
    pub slot: u32,
    pub target: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookKind {
    Branch,
    Prologue { len: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hook {
    pub site: Site,
    pub kind: HookKind,
}

impl Hook {
    pub const fn placeholder(name: &'static str) -> Self {
        Self {
            site: Site::placeholder(name),
            kind: HookKind::Branch,
        }
    }

    pub const fn is_known(&self) -> bool {
        self.site.is_known()
    }

    pub fn shape_ok(&self) -> bool {
        let b = self.site.bytes;
        match self.kind {
            HookKind::Branch => b.len() >= 5 && matches!(b[0], 0xE8 | 0xE9),
            HookKind::Prologue { len } => len >= 5 && b.len() >= len as usize,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Build {
    pub name: &'static str,
    pub timestamp: u32,
    pub size_of_image: u32,
    pub preferred_base: u64,
    pub input_dispatch: Hook,
    pub sites: &'static [Site],
    pub vtable_slots: &'static [VtableSlot],
}

pub trait Image {
    fn read(&self, rva: u32, len: usize) -> Option<&[u8]>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mismatch {
    Timestamp {
        found: u32,
    },
    SizeOfImage {
        found: u32,
    },
    ImageBase {
        found: u64,
    },
    Site(Site),
    VtableSlot {
        slot: VtableSlot,
        found: u64,
    },
    HookShape(Site),
}

impl Build {
    pub fn check_headers(&self, timestamp: u32, size_of_image: u32, image_base: u64) -> Result<(), Mismatch> {
        if timestamp != self.timestamp {
            return Err(Mismatch::Timestamp { found: timestamp });
        }
        if size_of_image != self.size_of_image {
            return Err(Mismatch::SizeOfImage { found: size_of_image });
        }
        if image_base != self.preferred_base {
            return Err(Mismatch::ImageBase { found: image_base });
        }
        Ok(())
    }

    pub fn verify(&self, image: &dyn Image) -> Result<(), Mismatch> {
        let check = |s: &Site| match image.read(s.rva, s.bytes.len()) {
            Some(b) if b == s.bytes => Ok(()),
            _ => Err(Mismatch::Site(*s)),
        };
        if self.input_dispatch.is_known() {
            if !self.input_dispatch.shape_ok() {
                return Err(Mismatch::HookShape(self.input_dispatch.site));
            }
            check(&self.input_dispatch.site)?;
        }
        for s in self.sites.iter().filter(|s| s.is_known()) {
            check(s)?;
        }
        for v in self.vtable_slots {
            let want = self.preferred_base + v.target as u64;
            let found = image
                .read(v.vtable + v.slot, 8)
                .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
                .unwrap_or(0);
            if found != want {
                return Err(Mismatch::VtableSlot { slot: *v, found });
            }
        }
        Ok(())
    }

    pub fn site(&self, name: &str) -> Option<&Site> {
        if self.input_dispatch.site.name == name {
            return Some(&self.input_dispatch.site);
        }
        self.sites.iter().find(|s| s.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_are_unique_and_counted() {
        for (i, a) in IMPORTS.iter().enumerate() {
            assert!(!IMPORTS[i + 1..].contains(a), "{a:?} listed twice");
        }
        assert_eq!(IMPORTS.len(), IMPORT_COUNT);
        assert_eq!(Imp::GET_MODULE_FILE_NAME_W as usize, IMPORT_COUNT - 1);
    }

    #[test]
    fn link_block_layout() {
        let l = Link::unlinked();
        assert_eq!(l.magic.to_le_bytes(), *b"VIPRLNK1");
        assert_eq!(l.linked, 0);
        assert_eq!(link_offsets::SIZE % 8, 0);
    }

    struct Fake(Vec<u8>);
    impl Image for Fake {
        fn read(&self, rva: u32, len: usize) -> Option<&[u8]> {
            self.0.get(rva as usize..rva as usize + len)
        }
    }

    const SITES: &[Site] = &[
        Site {
            name: "A",
            rva: 0x100,
            bytes: &[0x56, 0x57, 0x48, 0x83, 0xec, 0x28],
        },
        Site {
            name: "B",
            rva: 0x200,
            bytes: &[0xc3],
        },
        Site::placeholder("LATER"),
    ];
    const SLOTS: &[VtableSlot] = &[VtableSlot {
        name: "vt",
        vtable: 0x300,
        slot: 0x10,
        target: 0x100,
    }];

    fn branch(site: Site) -> Hook {
        Hook {
            site,
            kind: HookKind::Branch,
        }
    }

    fn build(hook: Hook) -> Build {
        Build {
            name: "fake",
            timestamp: 1,
            size_of_image: 0x1000,
            preferred_base: 0x1_4000_0000,
            input_dispatch: hook,
            sites: SITES,
            vtable_slots: SLOTS,
        }
    }

    fn image() -> Fake {
        let mut b = vec![0u8; 0x1000];
        b[0x100..0x106].copy_from_slice(&[0x56, 0x57, 0x48, 0x83, 0xec, 0x28]);
        b[0x200] = 0xc3;
        b[0x310..0x318].copy_from_slice(&0x1_4000_0100u64.to_le_bytes());
        b[0x400..0x405].copy_from_slice(&[0xe9, 0x10, 0, 0, 0]);
        Fake(b)
    }

    #[test]
    fn verify_accepts_matching_image_and_skips_placeholders() {
        let b = build(Hook::placeholder("HOOK"));
        assert_eq!(b.verify(&image()), Ok(()));
        let b = build(branch(Site {
            name: "HOOK",
            rva: 0x400,
            bytes: &[0xe9, 0x10, 0, 0, 0],
        }));
        assert_eq!(b.verify(&image()), Ok(()));
        let b = build(Hook {
            site: SITES[0],
            kind: HookKind::Prologue { len: 6 },
        });
        assert_eq!(b.verify(&image()), Ok(()));
        assert!(b.site("LATER").is_some_and(|s| !s.is_known()));
    }

    #[test]
    fn verify_names_the_first_difference() {
        let b = build(Hook::placeholder("HOOK"));
        let mut img = image();
        img.0[0x203] = 0xcc;
        assert_eq!(b.verify(&img), Ok(()));
        img.0[0x102] = 0x90;
        assert_eq!(b.verify(&img), Err(Mismatch::Site(SITES[0])));

        let mut img = image();
        img.0[0x311] = 0x02;
        assert_eq!(
            b.verify(&img),
            Err(Mismatch::VtableSlot {
                slot: SLOTS[0],
                found: 0x1_4000_0200
            })
        );
    }

    #[test]
    fn verify_rejects_a_hook_site_that_is_not_a_branch() {
        let mut img = image();
        img.0[0x400] = 0x90;
        let hook = Site {
            name: "HOOK",
            rva: 0x400,
            bytes: &[0x90, 0x10, 0, 0, 0],
        };
        assert_eq!(build(branch(hook)).verify(&img), Err(Mismatch::HookShape(hook)));
        let short = Hook {
            site: SITES[0],
            kind: HookKind::Prologue { len: 4 },
        };
        assert_eq!(build(short).verify(&image()), Err(Mismatch::HookShape(SITES[0])));
        let long = Hook {
            site: SITES[0],
            kind: HookKind::Prologue { len: 7 },
        };
        assert_eq!(build(long).verify(&image()), Err(Mismatch::HookShape(SITES[0])));
    }

    #[test]
    fn headers() {
        let b = build(Hook::placeholder("HOOK"));
        assert_eq!(b.check_headers(1, 0x1000, 0x1_4000_0000), Ok(()));
        assert_eq!(b.check_headers(2, 0x1000, 0x1_4000_0000), Err(Mismatch::Timestamp { found: 2 }));
        assert_eq!(
            b.check_headers(1, 0x2000, 0x1_4000_0000),
            Err(Mismatch::SizeOfImage { found: 0x2000 })
        );
    }

    #[test]
    fn commands_are_pinned_and_self_identify() {
        let b = &game::SUPPORTED;
        for (i, c) in game::COMMANDS.iter().enumerate() {
            assert!(!game::COMMANDS[i + 1..].iter().any(|d| d.hash == c.hash), "{} listed twice", c.name);
            assert!(c.id_matches_hash(), "{}: the id site is not `movabs rcx, hash`", c.name);
            let h = c.handler.bytes;
            assert!(h.windows(4).any(|w| w == [0x83, 0x79, 0x10, 0x00]), "{}: no argument-count check", c.name);
            assert!(c.id.rva > c.handler.rva && c.id.rva - c.handler.rva < 0x200, "{}: id outside the handler", c.name);
            for s in [&c.handler, &c.id] {
                assert!(b.sites.contains(s), "{} is not verified by the patcher", s.name);
            }
        }
        let wrong = Command { hash: 1, ..game::GET_GAME_TIMER };
        assert!(!wrong.id_matches_hash());
    }

    #[test]
    fn supported_build_is_consistent() {
        let b = &game::SUPPORTED;
        for (i, s) in b.sites.iter().enumerate() {
            assert!(!b.sites[i + 1..].iter().any(|t| t.name == s.name), "{} listed twice", s.name);
            assert!(s.is_known() || (s.rva == 0 && s.bytes.is_empty()), "{} is half filled in", s.name);
            assert!(s.bytes.len() <= 24, "{}: signatures stay short", s.name);
            assert!(s.rva < b.size_of_image);
        }
        assert!(b.input_dispatch.is_known() && b.input_dispatch.shape_ok());
        assert_eq!(b.input_dispatch.kind, HookKind::Prologue { len: 7 });
        assert_eq!(&b.input_dispatch.site.bytes[..7], &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30]);
        assert!(b.sites.iter().all(|s| s.is_known()), "no placeholders left");
        assert!(!b.sites.iter().any(|s| s.name == b.input_dispatch.site.name));
    }

    fn lea_target(site: &Site, at: usize) -> u32 {
        let d = i32::from_le_bytes(site.bytes[at + 3..at + 7].try_into().unwrap());
        (site.rva as i64 + at as i64 + 7 + d as i64) as u32
    }

    fn disp_at(site: &Site, at: usize) -> usize {
        u32::from_le_bytes(site.bytes[at..at + 4].try_into().unwrap()) as usize
    }

    #[test]
    fn carry_limit_offsets_match_their_sites() {
        use game::inventory as inv;
        let reads = [&game::INV_CARRY_LIMIT1_READ, &game::INV_CARRY_LIMIT2_READ, &game::INV_CARRY_LIMIT3_READ];
        for (site, &off) in reads.iter().zip(&inv::CARRY_LIMITS) {
            assert_eq!(&site.bytes[..4], &[0x89, 0xc7, 0x2b, 0xbe], "{}", site.name);
            assert_eq!(disp_at(site, 4), off, "{}", site.name);
        }
        assert_eq!(disp_at(&game::INV_CARRY_DEFAULTS_READ, 2), inv::CARRY_DEFAULTS[1]);
        assert_eq!(disp_at(&game::INV_CARRY_DEFAULTS_READ, 16), inv::CARRY_DEFAULTS[0]);
        assert_eq!(disp_at(&game::INV_CARRY_MAX2_READ, 2), inv::CARRY_MAXIMA[0]);
        assert_eq!(disp_at(&game::INV_CARRY_MAX3_READ, 2), inv::CARRY_MAXIMA[1]);
        assert_eq!(game::INV_CARRY_WEAPON_READ.bytes[3] as usize, game::WEAPON_INFO_WEAPON);
        assert_eq!(game::INV_CARRY_WEAPON_READ.rva, game::INV_CARRY_ROOM.rva + 0x18);
        assert_eq!(game::INV_CARRY_KIND_READ.bytes[3] as usize, game::WEAPON_INFO_DATA);
        assert_eq!(game::INV_CARRY_KIND_READ.bytes[11] as usize, game::WEAPON_DATA_CARRY_KIND);
        let call = game::INV_CARRY_DEFAULTS_READ.rva as i64 + 14 + disp_at(&game::INV_CARRY_DEFAULTS_READ, 10) as i32 as i64;
        assert_eq!(call as u32 + 0x14, game::INV_CARRY_MAX3_READ.rva);
    }

    #[test]
    fn audio_and_outfit_globals_match_their_sites() {
        assert_eq!(lea_target(&game::FRONTEND_AUDIO_READ, 0), game::FRONTEND_AUDIO);
        assert_eq!(&game::FRONTEND_AUDIO_READ.bytes[19..23], &game::FRONTEND_SOUND_LAST_ARG.to_le_bytes());
        assert_eq!(lea_target(&game::OUTFIT_LOCK_READ, 0), game::OUTFIT_LOCK);
        assert_eq!(lea_target(&game::OUTFIT_REQUEST, 14), game::OUTFIT_LOCK);
    }

    #[test]
    fn script_context_globals_match_their_sites() {
        assert_eq!(lea_target(&game::SCRIPT_LOCK_READ, 0), game::SCRIPT_LOCK);
        let c = game::CURRENT_SCRIPT_READ.bytes;
        assert_eq!(u32::from_le_bytes(c[15..19].try_into().unwrap()) as usize, game::TLS_SCRIPT_CONTEXT);
    }

    #[test]
    fn fire_pool_matches_start_fire_site() {
        let b = game::START_FIRE.bytes;
        assert_eq!(&b[14..17], &[0x48, 0x8d, 0x05]);
        assert_eq!(lea_target(&game::START_FIRE, 14), game::FIRE_POOL);
    }
}
