// Palmetto by Ipontech, built on Z-ROX. GPL-3.0-or-later with an attribution term (GPLv3 7(b)):
// copies and modified versions must keep these credits; see README.md, "License".

#![cfg(windows)]

use std::ffi::c_void;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{HMODULE, MAX_PATH};
use windows_sys::Win32::System::LibraryLoader::{DisableThreadLibraryCalls, GetModuleFileNameW};
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;

static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn module_path(module: HMODULE) -> Option<PathBuf> {
    let mut buf = [0u16; MAX_PATH as usize * 4];
    let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    (n > 0 && n < buf.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

fn start(module: HMODULE) {
    let log_path = module_path(module)
        .map(|p| p.with_extension("log"))
        .unwrap_or_else(|| PathBuf::from("Palmetto.log"));
    let file = std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(&log_path).ok();
    let file = Mutex::new(file);
    let started = std::time::Instant::now();
    let _ = palmetto_inject::SINK.set(Box::new(move |line: &str| {
        let text = format!("[{:>8.3}] {line}", started.elapsed().as_secs_f64());
        if let Ok(mut f) = file.lock() {
            if let Some(f) = f.as_mut() {
                let _ = writeln!(f, "{text}");
                let _ = f.flush();
            }
        }
        eprintln!("palmetto.dll: {text}");
    }));
    let say = |s: &str| {
        if let Some(f) = palmetto_inject::SINK.get() {
            f(s)
        }
    };
    match palmetto_inject::win::run_in_process() {
        Ok(msg) => say(&msg),
        Err(e) => say(&format!("Palmetto: {e}")),
    }
}

#[no_mangle]
pub extern "system" fn DllMain(module: HMODULE, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH && !STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        unsafe { DisableThreadLibraryCalls(module) };
        let module = module as usize;
        let _ = std::thread::Builder::new()
            .name("palmetto".into())
            .spawn(move || start(module as HMODULE));
    }
    1
}
