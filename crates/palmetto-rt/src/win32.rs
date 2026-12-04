use alloc::string::String;
use core::ffi::c_void;

pub type Hwnd = *mut c_void;
pub type Handle = *mut c_void;

pub const GWLP_WNDPROC: i32 = -4;
pub const WM_MOUSEWHEEL: u32 = 0x020A;

pub const MEM_COMMIT: u32 = 0x1000;
pub const MEM_RESERVE: u32 = 0x2000;
pub const MEM_RELEASE: u32 = 0x8000;
pub const PAGE_READWRITE: u32 = 0x04;
pub const PAGE_EXECUTE_READ: u32 = 0x20;
pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub struct Win32Api {
    pub virtual_alloc: unsafe extern "system" fn(*const c_void, usize, u32, u32) -> *mut c_void,
    pub virtual_free: unsafe extern "system" fn(*mut c_void, usize, u32) -> i32,
    pub virtual_protect: unsafe extern "system" fn(*const c_void, usize, u32, *mut u32) -> i32,
    pub flush_instruction_cache: unsafe extern "system" fn(Handle, *const c_void, usize) -> i32,
    pub get_current_process: unsafe extern "system" fn() -> Handle,
    pub get_current_process_id: unsafe extern "system" fn() -> u32,
    pub get_environment_variable_w: unsafe extern "system" fn(*const u16, *mut u16, u32) -> u32,
    pub get_async_key_state: unsafe extern "system" fn(i32) -> i16,
    pub get_foreground_window: unsafe extern "system" fn() -> Hwnd,
    pub get_window_thread_process_id: unsafe extern "system" fn(Hwnd, *mut u32) -> u32,
    pub get_window_long_ptr_w: unsafe extern "system" fn(Hwnd, i32) -> isize,
    pub set_window_long_ptr_w: unsafe extern "system" fn(Hwnd, i32, isize) -> isize,
    pub call_window_proc_w: unsafe extern "system" fn(isize, Hwnd, u32, usize, isize) -> isize,
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod imp {
    use super::*;
    use alloc::vec::Vec;
    use core::cell::UnsafeCell;
    use core::mem::MaybeUninit;
    use core::sync::atomic::{AtomicU8, Ordering};

    struct ApiCell(UnsafeCell<MaybeUninit<Win32Api>>);
    unsafe impl Sync for ApiCell {}

    static API_STATE: AtomicU8 = AtomicU8::new(0);
    static API_CELL: ApiCell = ApiCell(UnsafeCell::new(MaybeUninit::uninit()));

    pub fn api() -> Option<&'static Win32Api> {
        loop {
            match API_STATE.load(Ordering::Acquire) {
                2 => {
                    return Some(unsafe { (*API_CELL.0.get()).assume_init_ref() });
                }
                3 => return None,
                0 => {
                    if API_STATE
                        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                    {
                        match unsafe { resolve_all() } {
                            Some(resolved) => {
                                unsafe { (*API_CELL.0.get()).write(resolved) };
                                API_STATE.store(2, Ordering::Release);
                                return Some(unsafe { (*API_CELL.0.get()).assume_init_ref() });
                            }
                            None => {
                                API_STATE.store(3, Ordering::Release);
                                return None;
                            }
                        }
                    }
                }
                _ => core::hint::spin_loop(),
            }
        }
    }

    #[inline]
    unsafe fn peb_ptr() -> *const u8 {
        let peb: *const u8;
        core::arch::asm!(
            "mov {}, gs:[0x60]",
            out(reg) peb,
            options(nostack, pure, readonly)
        );
        peb
    }

    fn utf16_eq_ascii_ignore_case(wide: &[u16], ascii: &str) -> bool {
        let bytes = ascii.as_bytes();
        if wide.len() != bytes.len() {
            return false;
        }
        for (&w, &b) in wide.iter().zip(bytes.iter()) {
            if w > 0x7F || (w as u8).to_ascii_lowercase() != b.to_ascii_lowercase() {
                return false;
            }
        }
        true
    }

    pub unsafe fn find_module(name: &str) -> Option<*const u8> {
        let peb = peb_ptr();
        if peb.is_null() {
            return None;
        }
        let ldr = *(peb.add(0x18) as *const *const u8);
        if ldr.is_null() {
            return None;
        }
        let head = ldr.add(0x20);
        let mut cur = *(head as *const *const u8);
        for _ in 0..4096 {
            if cur.is_null() || cur == head {
                break;
            }
            let dll_base = *(cur.add(0x20) as *const *const u8);
            let name_len_bytes = *(cur.add(0x48) as *const u16) as usize;
            let name_buf = *(cur.add(0x50) as *const *const u16);
            if !dll_base.is_null() && !name_buf.is_null() && name_len_bytes >= 2 {
                let wide = core::slice::from_raw_parts(name_buf, name_len_bytes / 2);
                if utf16_eq_ascii_ignore_case(wide, name) {
                    return Some(dll_base);
                }
            }
            cur = *(cur as *const *const u8);
        }
        None
    }

    unsafe fn cstr_eq(ptr: *const u8, target: &[u8]) -> bool {
        for (i, &b) in target.iter().enumerate() {
            if *ptr.add(i) != b {
                return false;
            }
        }
        *ptr.add(target.len()) == 0
    }

    unsafe fn find_export_depth(
        module_base: *const u8,
        name: &str,
        depth: u8,
    ) -> Option<*const c_void> {
        if module_base.is_null() || depth > 4 {
            return None;
        }
        if *(module_base as *const u16) != 0x5A4D {
            return None;
        }
        let e_lfanew = *(module_base.add(0x3C) as *const u32) as usize;
        let nt = module_base.add(e_lfanew);
        if *(nt as *const u32) != 0x0000_4550 {
            return None;
        }
        if *(nt.add(0x18) as *const u16) != 0x020B {
            return None;
        }
        let num_dirs = *(nt.add(0x84) as *const u32);
        if num_dirs == 0 {
            return None;
        }
        let export_rva = *(nt.add(0x88) as *const u32) as usize;
        let export_size = *(nt.add(0x8C) as *const u32) as usize;
        if export_rva == 0 || export_size == 0 {
            return None;
        }

        let exp = module_base.add(export_rva);
        let num_funcs = *(exp.add(0x14) as *const u32) as usize;
        let num_names = *(exp.add(0x18) as *const u32) as usize;
        let funcs_rva = *(exp.add(0x1C) as *const u32) as usize;
        let names_rva = *(exp.add(0x20) as *const u32) as usize;
        let ords_rva = *(exp.add(0x24) as *const u32) as usize;
        if num_funcs == 0 || num_names == 0 || funcs_rva == 0 || names_rva == 0 || ords_rva == 0 {
            return None;
        }

        let funcs = module_base.add(funcs_rva) as *const u32;
        let names = module_base.add(names_rva) as *const u32;
        let ords = module_base.add(ords_rva) as *const u16;
        let target = name.as_bytes();

        for i in 0..num_names {
            let name_rva = *names.add(i) as usize;
            if name_rva == 0 {
                continue;
            }
            let sym_ptr = module_base.add(name_rva);
            if cstr_eq(sym_ptr, target) {
                let ord = *ords.add(i) as usize;
                if ord >= num_funcs {
                    return None;
                }
                let func_rva = *funcs.add(ord) as usize;
                if func_rva == 0 {
                    return None;
                }
                if func_rva >= export_rva && func_rva < export_rva + export_size {
                    return resolve_forwarder(module_base.add(func_rva), depth + 1);
                }
                return Some(module_base.add(func_rva) as *const c_void);
            }
        }
        None
    }

    unsafe fn resolve_forwarder(fwd_ptr: *const u8, depth: u8) -> Option<*const c_void> {
        let mut len = 0usize;
        while len < 256 && *fwd_ptr.add(len) != 0 {
            len += 1;
        }
        let fwd = core::str::from_utf8(core::slice::from_raw_parts(fwd_ptr, len)).ok()?;
        let dot = fwd.rfind('.')?;
        let dll_stem = &fwd[..dot];
        let sym = &fwd[dot + 1..];
        if dll_stem.is_empty() || sym.is_empty() || sym.starts_with('#') {
            return None;
        }
        let mut dll_name = String::with_capacity(dll_stem.len() + 4);
        dll_name.push_str(dll_stem);
        if !dll_stem.ends_with(".dll") && !dll_stem.ends_with(".DLL") {
            dll_name.push_str(".dll");
        }
        let target_base = find_module(&dll_name)?;
        find_export_depth(target_base, sym, depth)
    }

    pub unsafe fn find_export(module_base: *const u8, name: &str) -> Option<*const c_void> {
        find_export_depth(module_base, name, 0)
    }

    pub unsafe fn resolve_proc(module: &str, name: &str) -> Option<*const c_void> {
        let base = find_module(module)?;
        find_export(base, name)
    }

    unsafe fn resolve_kernel(
        kernelbase: Option<*const u8>,
        kernel32: Option<*const u8>,
        name: &str,
    ) -> Option<*const c_void> {
        if let Some(kb) = kernelbase {
            if let Some(p) = find_export(kb, name) {
                return Some(p);
            }
        }
        if let Some(k32) = kernel32 {
            if let Some(p) = find_export(k32, name) {
                return Some(p);
            }
        }
        None
    }

    unsafe fn resolve_all() -> Option<Win32Api> {
        let kernelbase = find_module("kernelbase.dll");
        let kernel32 = find_module("kernel32.dll");
        let user32 = find_module("user32.dll")?;

        let virtual_alloc = resolve_kernel(kernelbase, kernel32, "VirtualAlloc")?;
        let virtual_free = resolve_kernel(kernelbase, kernel32, "VirtualFree")?;
        let virtual_protect = resolve_kernel(kernelbase, kernel32, "VirtualProtect")?;
        let flush_instruction_cache =
            resolve_kernel(kernelbase, kernel32, "FlushInstructionCache")?;
        let get_current_process = resolve_kernel(kernelbase, kernel32, "GetCurrentProcess")?;
        let get_current_process_id = resolve_kernel(kernelbase, kernel32, "GetCurrentProcessId")?;
        let get_environment_variable_w =
            resolve_kernel(kernelbase, kernel32, "GetEnvironmentVariableW")?;

        let get_async_key_state = find_export(user32, "GetAsyncKeyState")?;
        let get_foreground_window = find_export(user32, "GetForegroundWindow")?;
        let get_window_thread_process_id = find_export(user32, "GetWindowThreadProcessId")?;
        let get_window_long_ptr_w = find_export(user32, "GetWindowLongPtrW")?;
        let set_window_long_ptr_w = find_export(user32, "SetWindowLongPtrW")?;
        let call_window_proc_w = find_export(user32, "CallWindowProcW")?;

        Some(Win32Api {
            virtual_alloc: core::mem::transmute(virtual_alloc),
            virtual_free: core::mem::transmute(virtual_free),
            virtual_protect: core::mem::transmute(virtual_protect),
            flush_instruction_cache: core::mem::transmute(flush_instruction_cache),
            get_current_process: core::mem::transmute(get_current_process),
            get_current_process_id: core::mem::transmute(get_current_process_id),
            get_environment_variable_w: core::mem::transmute(get_environment_variable_w),
            get_async_key_state: core::mem::transmute(get_async_key_state),
            get_foreground_window: core::mem::transmute(get_foreground_window),
            get_window_thread_process_id: core::mem::transmute(get_window_thread_process_id),
            get_window_long_ptr_w: core::mem::transmute(get_window_long_ptr_w),
            set_window_long_ptr_w: core::mem::transmute(set_window_long_ptr_w),
            call_window_proc_w: core::mem::transmute(call_window_proc_w),
        })
    }

    pub fn env_var(name: &str) -> Option<String> {
        let api = api()?;
        let mut wide_name: Vec<u16> = name.encode_utf16().collect();
        wide_name.push(0);
        let mut buf = [0u16; 256];
        let n = unsafe {
            (api.get_environment_variable_w)(wide_name.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
        } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..n]))
    }

    #[inline]
    pub fn async_key_down(vk: i32) -> bool {
        let Some(api) = api() else {
            return false;
        };
        unsafe { (api.get_async_key_state)(vk) < 0 }
    }

    pub fn focused_window() -> Option<Hwnd> {
        let api = api()?;
        let mut pid = 0u32;
        unsafe {
            let hwnd = (api.get_foreground_window)();
            if hwnd.is_null() {
                return None;
            }
            (api.get_window_thread_process_id)(hwnd, &mut pid);
            (pid == (api.get_current_process_id)()).then_some(hwnd)
        }
    }

    pub unsafe fn get_window_long_ptr(hwnd: Hwnd, index: i32) -> isize {
        let Some(api) = api() else {
            return 0;
        };
        (api.get_window_long_ptr_w)(hwnd, index)
    }

    pub unsafe fn set_window_long_ptr(hwnd: Hwnd, index: i32, new_val: isize) -> isize {
        let Some(api) = api() else {
            return 0;
        };
        (api.set_window_long_ptr_w)(hwnd, index, new_val)
    }

    pub unsafe fn call_window_proc(
        prev: isize,
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        let Some(api) = api() else {
            return 0;
        };
        (api.call_window_proc_w)(prev, hwnd, msg, wparam, lparam)
    }

    pub fn current_process_id() -> u32 {
        let Some(api) = api() else {
            return 0;
        };
        unsafe { (api.get_current_process_id)() }
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod imp {
    use super::*;

    pub unsafe fn find_module(_name: &str) -> Option<*const u8> {
        None
    }

    pub unsafe fn find_export(_module_base: *const u8, _name: &str) -> Option<*const c_void> {
        None
    }

    pub unsafe fn resolve_proc(_module: &str, _name: &str) -> Option<*const c_void> {
        None
    }

    pub fn env_var(_name: &str) -> Option<String> {
        None
    }

    pub fn async_key_down(_vk: i32) -> bool {
        false
    }

    pub fn focused_window() -> Option<Hwnd> {
        None
    }

    pub unsafe fn get_window_long_ptr(_hwnd: Hwnd, _index: i32) -> isize {
        0
    }

    pub unsafe fn set_window_long_ptr(_hwnd: Hwnd, _index: i32, _new_val: isize) -> isize {
        0
    }

    pub unsafe fn call_window_proc(
        _prev: isize,
        _hwnd: Hwnd,
        _msg: u32,
        _wparam: usize,
        _lparam: isize,
    ) -> isize {
        0
    }

    pub fn current_process_id() -> u32 {
        0
    }
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub use imp::api;
pub use imp::{
    async_key_down, call_window_proc, current_process_id, env_var, find_export, find_module,
    focused_window, get_window_long_ptr, resolve_proc, set_window_long_ptr,
};
