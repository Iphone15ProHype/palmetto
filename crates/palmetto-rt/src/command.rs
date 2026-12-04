use crate::link::game_addr;
use crate::math::Vec3;
use palmetto_layout::game as g;
use palmetto_layout::Command;

pub const MAX_ARGS: usize = 32;
pub const MAX_RESULT: usize = 8;

#[repr(C, align(8))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Handle(pub [u64; 2]);

impl Handle {
    pub const NONE: Handle = Handle([0, 0]);
    pub fn is_none(&self) -> bool {
        self.0[0] == 0
    }
}

#[repr(C, align(16))]
#[derive(Clone)]
pub struct Args {
    slots: [u64; MAX_ARGS],
    len: usize,
}

impl Default for Args {
    fn default() -> Self {
        Self::new()
    }
}

impl Args {
    pub const fn new() -> Self {
        Self { slots: [0; MAX_ARGS], len: 0 }
    }

    pub fn slots(&self) -> &[u64] {
        &self.slots[..self.len]
    }

    pub fn push_slots(&mut self, v: &[u64]) -> &mut Self {
        assert!(self.len + v.len() <= MAX_ARGS, "too many command arguments");
        self.slots[self.len..self.len + v.len()].copy_from_slice(v);
        self.len += v.len();
        self
    }

    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.push_slots(&[v])
    }
    pub fn i32(&mut self, v: i32) -> &mut Self {
        self.u64(v as u32 as u64)
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.u64(v as u64)
    }
    pub fn f32(&mut self, v: f32) -> &mut Self {
        self.u64(v.to_bits() as u64)
    }
    pub fn bool(&mut self, v: bool) -> &mut Self {
        self.u64(v as u64)
    }
    pub fn ptr<T>(&mut self, p: *const T) -> &mut Self {
        self.u64(p as usize as u64)
    }
    pub fn vec3(&mut self, v: Vec3) -> &mut Self {
        self.push_slots(&vec3_slots(v))
    }
    pub fn handle(&mut self, h: Handle) -> &mut Self {
        self.push_slots(&h.0)
    }
}

pub fn vec3_slots(v: Vec3) -> [u64; 2] {
    [
        v.x.to_bits() as u64 | (v.y.to_bits() as u64) << 32,
        v.z.to_bits() as u64,
    ]
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Results(pub [u64; MAX_RESULT]);

impl Results {
    pub fn u64(&self) -> u64 {
        self.0[0]
    }
    pub fn i32(&self) -> i32 {
        self.0[0] as u32 as i32
    }
    pub fn u32(&self) -> u32 {
        self.0[0] as u32
    }
    pub fn f32(&self) -> f32 {
        f32::from_bits(self.0[0] as u32)
    }
    pub fn bool(&self) -> bool {
        self.0[0] as u32 != 0
    }
    pub fn vec3(&self) -> Vec3 {
        let (a, b) = (self.0[0], self.0[1]);
        Vec3::new(f32::from_bits(a as u32), f32::from_bits((a >> 32) as u32), f32::from_bits(b as u32))
    }
    pub fn handle(&self) -> Handle {
        Handle([self.0[0], self.0[1]])
    }
}

#[repr(C)]
struct Ctx {
    args: *mut u64,
    result: *mut u64,
    arg_count: u32,
    result_count: u32,
}

const _: () = {
    use core::mem::{offset_of, size_of};
    assert!(offset_of!(Ctx, args) == g::command_ctx::ARGS);
    assert!(offset_of!(Ctx, result) == g::command_ctx::RESULT);
    assert!(offset_of!(Ctx, arg_count) == g::command_ctx::ARG_COUNT);
    assert!(offset_of!(Ctx, result_count) == g::command_ctx::RESULT_COUNT);
    assert!(size_of::<Ctx>() == g::command_ctx::SIZE);
};

pub unsafe fn invoke(handler: usize, args: &Args, result_slots: u32) -> Results {
    let mut a = args.clone();
    let mut r = Results([0; MAX_RESULT]);
    let mut ctx = Ctx {
        args: a.slots.as_mut_ptr(),
        result: r.0.as_mut_ptr(),
        arg_count: args.len as u32,
        result_count: result_slots.min(MAX_RESULT as u32),
    };
    let f: extern "C" fn(*mut Ctx) = core::mem::transmute(handler);
    f(&mut ctx);
    r
}

pub unsafe fn call(c: &Command, args: &Args, result_slots: u32) -> Results {
    debug_assert!(c.handler.is_known());
    invoke(game_addr(c.handler.rva), args, result_slots)
}

pub unsafe fn entity_from_handle(h: Handle) -> usize {
    crate::engine::entity_from_script_handle(h.0)
}

const PROLOGUE_WINDOW: usize = 64;
const ID_WINDOW: usize = 40;

pub fn decode_handler(img: &dyn palmetto_layout::Image, rva: u32) -> Option<(u64, u32)> {
    let b = img.read(rva, PROLOGUE_WINDOW + 4 + 3 + 6)?;
    let i = b[..PROLOGUE_WINDOW + 4].windows(4).position(|w| w == [0x83, 0x79, 0x10, 0x00])?;
    let j = i + 4;
    let mut target = None;
    for k in [j, j + 3] {
        if b[k] == 0x78 {
            target = Some(rva as i64 + k as i64 + 2 + b[k + 1] as i8 as i64);
            break;
        }
        if b[k] == 0x0f && b[k + 1] == 0x88 {
            let d = i32::from_le_bytes([b[k + 2], b[k + 3], b[k + 4], b[k + 5]]);
            target = Some(rva as i64 + k as i64 + 6 + d as i64);
            break;
        }
    }
    let t = u32::try_from(target?).ok()?;
    let c = img.read(t, ID_WINDOW + 10)?;
    (0..ID_WINDOW).find_map(|m| {
        let ok = matches!(c[m], 0x48 | 0x49) && (0xb8..=0xbf).contains(&c[m + 1]);
        ok.then(|| {
            let mut h = [0u8; 8];
            h.copy_from_slice(&c[m + 2..m + 10]);
            (u64::from_le_bytes(h), t + m as u32)
        })
    })
}

pub fn index_handlers(img: &dyn palmetto_layout::Image, pdata: u32, count: u32, limit: u32) -> alloc::vec::Vec<(u64, u32)> {
    let mut out = alloc::vec::Vec::new();
    for n in 0..count {
        let Some(e) = img.read(pdata + 12 * n, 4) else { break };
        let begin = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
        if begin == 0 || begin >= limit {
            continue;
        }
        if let Some((h, _)) = decode_handler(img, begin) {
            out.push((h, begin));
        }
    }
    out.sort_unstable();
    let mut i = 0;
    while i < out.len() {
        let mut j = i + 1;
        while j < out.len() && out[j].0 == out[i].0 {
            j += 1;
        }
        if j - i > 1 && out[i..j].iter().any(|e| e.1 != out[i].1) {
            out.drain(i..j);
        } else {
            out.drain(i + 1..j);
            i += 1;
        }
    }
    out
}

pub struct GameImage {
    base: usize,
    size: u32,
    pdata: (u32, u32),
}

impl GameImage {
    fn slice(&self, rva: u32, len: usize) -> &[u8] {
        unsafe { core::slice::from_raw_parts((self.base + rva as usize) as *const u8, len) }
    }

    fn read_any(&self, rva: u32, len: usize) -> Option<&[u8]> {
        let end = (rva as usize).checked_add(len)?;
        let (p, n) = self.pdata;
        let in_code = rva >= g::CODE_START && end <= self.size as usize;
        let in_pdata = rva >= p && end <= p as usize + 12 * n as usize;
        (self.base != 0 && (in_code || in_pdata)).then(|| self.slice(rva, len))
    }
}

impl palmetto_layout::Image for GameImage {
    fn read(&self, rva: u32, len: usize) -> Option<&[u8]> {
        self.read_any(rva, len)
    }
}

pub unsafe fn index_running_game() -> alloc::vec::Vec<(u64, u32)> {
    let img = GameImage {
        base: crate::link::game_base(),
        size: g::CODE_END,
        pdata: (g::EXCEPTION_TABLE.rva, g::EXCEPTION_TABLE_ENTRIES),
    };
    index_image(&img)
}

fn index_image(img: &GameImage) -> alloc::vec::Vec<(u64, u32)> {
    let (rva, n) = img.pdata;
    let t = g::EXCEPTION_TABLE;
    if img.read_any(rva, t.bytes.len()) != Some(t.bytes) {
        return alloc::vec::Vec::new();
    }
    index_handlers(img, rva, n, g::CODE_END)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_follow_the_vm_layout() {
        let mut a = Args::new();
        a.i32(-1).f32(1.5).bool(true).vec3(Vec3::new(1.0, 2.0, 3.0)).handle(Handle([7, 8])).u32(5);
        let s = a.slots();
        assert_eq!(s.len(), 8);
        assert_eq!(s[0], 0xFFFF_FFFF, "an int fills the low half only");
        assert_eq!(s[1], 1.5f32.to_bits() as u64);
        assert_eq!(s[2], 1);
        assert_eq!(s[3], 1.0f32.to_bits() as u64 | (2.0f32.to_bits() as u64) << 32);
        assert_eq!(s[4], 3.0f32.to_bits() as u64);
        assert_eq!(&s[5..7], &[7, 8]);
        assert_eq!(s[7], 5);
    }

    #[test]
    fn results_decode() {
        let mut r = Results([0; MAX_RESULT]);
        r.0[0] = (-3i32) as u32 as u64 | 0xdead_0000_0000;
        assert_eq!(r.i32(), -3);
        assert!(r.bool());
        let v = vec3_slots(Vec3::new(-1.0, 0.5, 9.0));
        r.0[..2].copy_from_slice(&v);
        assert_eq!(r.vec3(), Vec3::new(-1.0, 0.5, 9.0));
        assert_eq!(r.handle(), Handle(v));
        r.0[0] = 2.5f32.to_bits() as u64;
        assert_eq!(r.f32(), 2.5);
    }

    #[test]
    #[should_panic(expected = "too many")]
    fn argument_overflow_is_caught() {
        let mut a = Args::new();
        for _ in 0..=MAX_ARGS {
            a.u64(0);
        }
    }

    extern "C" fn fake(ctx: *mut Ctx) {
        unsafe {
            let c = &mut *ctx;
            if (c.arg_count as i32) < 0 {
                *c.args = 0x1234;
            }
            let a = *c.args as u32 as i32;
            let b = *c.args.add(1) as u32 as i32;
            *c.result = (a + b) as u32 as u64;
            *c.result.add(1) = c.arg_count as u64 | (c.result_count as u64) << 32;
        }
    }

    #[test]
    fn invoke_builds_the_context() {
        let mut a = Args::new();
        a.i32(40).i32(2);
        let r = unsafe { invoke(fake as extern "C" fn(*mut Ctx) as usize, &a, 1) };
        assert_eq!(r.i32(), 42);
        assert_eq!(r.0[1], 2 | 1 << 32, "counts in slots");
        assert_eq!(a.slots(), &[40, 2], "the caller's arguments are not written");
    }

    struct Fake(alloc::vec::Vec<u8>);
    impl palmetto_layout::Image for Fake {
        fn read(&self, rva: u32, len: usize) -> Option<&[u8]> {
            self.0.get(rva as usize..rva as usize + len)
        }
    }

    fn handler(img: &mut [u8], at: usize, hash: u64, long_js: bool) {
        let mut c = alloc::vec![0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce];
        if long_js {
            c.extend([0x0f, 0x88, 0x20, 0, 0, 0]);
        } else {
            c.extend([0x78, 0x20]);
        }
        img[at..at + c.len()].copy_from_slice(&c);
        let t = at + c.len() + 0x20;
        img[t..t + 3].copy_from_slice(&[0x48, 0x8b, 0x06]);
        img[t + 3] = 0x48;
        img[t + 4] = 0xb9;
        img[t + 5..t + 13].copy_from_slice(&hash.to_le_bytes());
    }

    #[test]
    fn handlers_are_found_by_reading_code() {
        let mut b = alloc::vec![0xccu8; 0x2000];
        handler(&mut b, 0x100, 0x1111_2222_3333_4444, false);
        handler(&mut b, 0x200, 0x5555_6666_7777_8888, true);
        handler(&mut b, 0x300, 0x5555_6666_7777_8888, false);
        handler(&mut b, 0x1800, 0x9999, false);
        b[0x400..0x404].copy_from_slice(&[0x83, 0x79, 0x10, 0x00]);
        for (n, f) in [0x100u32, 0x200, 0x300, 0x400, 0, 0x1800].iter().enumerate() {
            let e = 0x1000 + 12 * n;
            b[e..e + 4].copy_from_slice(&f.to_le_bytes());
        }
        let img = Fake(b);
        assert_eq!(decode_handler(&img, 0x100), Some((0x1111_2222_3333_4444, 0x100 + 14 + 0x20 + 3)));
        assert_eq!(decode_handler(&img, 0x200).map(|d| d.0), Some(0x5555_6666_7777_8888));
        assert_eq!(decode_handler(&img, 0x400), None);
        assert_eq!(decode_handler(&img, 0x1ff0), None, "reads past the end are refused");
        let idx = index_handlers(&img, 0x1000, 6, 0x1000);
        assert_eq!(idx, alloc::vec![(0x1111_2222_3333_4444, 0x100)]);
    }

    #[test]
    fn index_the_real_executable() {
        let Ok(path) = std::env::var("PALMETTO_GAME_EXE") else { return };
        let f = std::fs::read(path).unwrap();
        let rd = |o: usize| u32::from_le_bytes(f[o..o + 4].try_into().unwrap()) as usize;
        let pe = rd(0x3c);
        let (nsec, optsz) = (u16::from_le_bytes([f[pe + 6], f[pe + 7]]) as usize, u16::from_le_bytes([f[pe + 20], f[pe + 21]]) as usize);
        let mut img = alloc::vec![0u8; g::SIZE_OF_IMAGE as usize];
        img[..0x1000].copy_from_slice(&f[..0x1000]);
        for i in 0..nsec {
            let sh = pe + 24 + optsz + 40 * i;
            let (va, raw, ptr) = (rd(sh + 12), rd(sh + 16), rd(sh + 20));
            if raw > 0 && va + raw <= img.len() {
                img[va..va + raw].copy_from_slice(&f[ptr..ptr + raw]);
            }
        }
        let gi = GameImage { base: img.as_ptr() as usize, size: g::CODE_END, pdata: (g::EXCEPTION_TABLE.rva, g::EXCEPTION_TABLE_ENTRIES) };
        let idx = index_image(&gi);
        assert!(idx.len() > 6700, "{}", idx.len());
        for c in g::COMMANDS {
            let found = idx.binary_search_by_key(&c.hash, |e| e.0).map(|i| idx[i].1);
            assert_eq!(found, Ok(c.handler.rva), "{}", c.name);
        }
    }
}
