// Palmetto by Ipontech, built on Z-ROX. GPL-3.0-or-later with an attribution term (GPLv3 7(b)):
// copies and modified versions must keep these credits; see README.md, "License".

#[cfg(windows)]
pub static SINK: std::sync::OnceLock<Box<dyn Fn(&str) + Send + Sync>> = std::sync::OnceLock::new();

macro_rules! say {
    ($($t:tt)*) => {{
        let s = format!($($t)*);
        match crate::SINK.get() {
            Some(f) => f(&s),
            None => println!("{s}"),
        }
    }};
}

#[cfg(windows)]
pub mod win {
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use palmetto_layout::game::SUPPORTED;
    use palmetto_patch::pe::Pe;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        CONTEXT, CONTEXT_CONTROL_AMD64, FlushInstructionCache, GetThreadContext, ReadProcessMemory, WriteProcessMemory,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS, TH32CS_SNAPTHREAD,
        THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_FREE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE, PAGE_GUARD, PAGE_NOACCESS,
        VirtualAllocEx, VirtualProtectEx, VirtualQueryEx,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThreadId, GetExitCodeProcess, GetProcessId, OpenProcess, OpenThread, PROCESS_ALL_ACCESS, ResumeThread, SuspendThread, THREAD_GET_CONTEXT,
        THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
    };

    const SECTION: &str = ".palm";

    struct Link {
        image_base: u64,
        size_of_image: u32,
        section_rva: u32,
        section: Vec<u8>,
        relocs: Vec<u32>,
        hook_site: u32,
        hook_old: Vec<u8>,
        hook_new: Vec<u8>,
    }

    pub fn run(auto: bool) -> Result<String, String> {
        say!("Palmetto trainer");
        say!("waiting for the game to run (start it with any build)...");
        let until = auto.then(|| Instant::now() + Duration::from_secs(30 * 60));
        let (pid, process, base) = wait_for_game(SUPPORTED.timestamp, SUPPORTED.size_of_image, until)
            .ok_or("no game started within 30 minutes; nothing was changed")?;
        say!("found the game in process {pid} at {base:#x}");
        let named = std::env::var_os("PALMETTO_GAME")
            .map(std::path::PathBuf::from)
            .filter(|p| palmetto_patch::find::validate_game(p).is_ok());
        let game = match game_from_command_line(process).or(named) {
            Some(p) => p,
            None if auto => {
                unsafe { CloseHandle(process) };
                return Err("cannot tell which game file runs (set PALMETTO_GAME); nothing was changed".into());
            }
            None => palmetto_patch::find::game()?,
        };
        say!("game file: {}", game.display());
        let first = link(&game, None)?;
        if let Err(e) = wait_ready(process, base, &first) {
            unsafe { CloseHandle(process) };
            return Err(e);
        }
        if auto {
            let site = base + first.hook_site as usize;
            if read(process, site, 5).is_some_and(|now| is_older_hook(&now, site, base, &first)) {
                unsafe { CloseHandle(process) };
                return Ok("Palmetto is already in this game; left as it is.".into());
            }
        }
        let result = place(process, base, &first).and_then(|at| {
            let rva = (at - base) as u32;
            let link = if rva == first.section_rva { first } else { link(&game, Some(rva))? };
            inject(process, base, &link)
        });
        unsafe { CloseHandle(process) };
        result
    }

    pub fn run_in_process() -> Result<String, String> {
        let process = unsafe { GetCurrentProcess() };
        let until = Instant::now() + Duration::from_secs(30 * 60);
        say!("Palmetto (DLL) in process {}: waiting for the game to load...", unsafe { GetProcessId(process) });
        let base = loop {
            if let Some(base) = find_image(process, SUPPORTED.timestamp, SUPPORTED.size_of_image) {
                break base;
            }
            if Instant::now() > until {
                return Err("the game did not load in this process within 30 minutes; nothing was changed".into());
            }
            std::thread::sleep(Duration::from_millis(500));
        };
        say!("found the game at {base:#x}");
        let named = std::env::var_os("PALMETTO_GAME")
            .map(std::path::PathBuf::from)
            .filter(|p| palmetto_patch::find::validate_game(p).is_ok());
        let game = game_from_command_line(process)
            .or(named)
            .ok_or("cannot tell which game file runs (set PALMETTO_GAME); nothing was changed")?;
        say!("game file: {}", game.display());
        let first = link(&game, None)?;
        wait_ready(process, base, &first)?;
        let site = base + first.hook_site as usize;
        if read(process, site, 5).is_some_and(|now| is_older_hook(&now, site, base, &first)) {
            return Ok("Palmetto is already in this game; left as it is.".into());
        }
        let at = place(process, base, &first)?;
        let rva = (at - base) as u32;
        let link = if rva == first.section_rva { first } else { link(&game, Some(rva))? };
        inject(process, base, &link)
    }

    pub fn remove(purge: bool) -> Result<String, String> {
        say!("Palmetto: removing");
        let (pid, process, base) = wait_for_game(SUPPORTED.timestamp, SUPPORTED.size_of_image, Some(Instant::now()))
            .ok_or("the game is not running; nothing to remove")?;
        say!("found the game in process {pid} at {base:#x}");
        let named = std::env::var_os("PALMETTO_GAME")
            .map(std::path::PathBuf::from)
            .filter(|p| palmetto_patch::find::validate_game(p).is_ok());
        let game = match game_from_command_line(process).or(named) {
            Some(p) => p,
            None => match palmetto_patch::find::game() {
                Ok(p) => p,
                Err(e) => {
                    unsafe { CloseHandle(process) };
                    return Err(e);
                }
            },
        };
        let result = link(&game, None).and_then(|l| {
            let site = base + l.hook_site as usize;
            let now = read(process, site, l.hook_old.len()).ok_or("cannot read the game's code")?;
            if now == l.hook_old {
                return Ok("Palmetto is not in this game; nothing to remove.".to_string());
            }
            if !is_older_hook(&now, site, base, &l) {
                return Err("the game's code at the hook is not Palmetto's; nothing was changed".into());
            }
            write_code(process, site, &l.hook_old)?;
            Ok(concat!(
                "Palmetto is out of the game: the game's own code is back. Anything it had switched on ",
                "(invincible, never wanted...) stays until you turn it off or reload a save; use ",
                "\"Unload Palmetto\" in its menu first to put those back."
            )
            .to_string())
        });
        unsafe { CloseHandle(process) };
        let mut msg = result?;
        if purge {
            if let Some(dir) = game.parent() {
                let mut gone = Vec::new();
                for f in ["palmetto.log", "palmetto.toml"] {
                    if std::fs::remove_file(dir.join(f)).is_ok() {
                        gone.push(f.to_string());
                    }
                }
                if std::fs::remove_dir_all(dir.join("mods").join("palmetto")).is_ok() {
                    gone.push("mods\\palmetto".to_string());
                }
                msg += &if gone.is_empty() {
                    "\nNo Palmetto files in the game folder.".to_string()
                } else {
                    format!("\nDeleted from the game folder: {}", gone.join(", "))
                };
            }
        }
        Ok(msg)
    }

    fn link(game: &std::path::Path, section_rva: Option<u32>) -> Result<Link, String> {
        let dll = palmetto_patch::easy::default_mod().ok_or("this Palmetto.exe carries no trainer")?;
        let config = palmetto_patch::config_text(&palmetto_patch::easy::default_config()?).map_err(|e| e.0)?;
        let inputs = [palmetto_patch::ModInput { name: "palmetto".into(), dll, config }];
        let exe = std::fs::read(game).map_err(|e| format!("cannot read {}: {e}", game.display()))?;
        let (out, report) = palmetto_patch::patch_mods_at(&exe, &inputs, &SUPPORTED, section_rva).map_err(|e| e.0)?;
        let pe = Pe::parse(&exe).map_err(|e| e.0)?;
        let out_pe = Pe::parse(&out).map_err(|e| e.0)?;
        let sec = out_pe
            .sections
            .iter()
            .find(|s| s.name() == SECTION)
            .ok_or("the linked file has no .palm section")?;
        let raw = out
            .get(sec.raw_offset as usize..(sec.raw_offset + sec.raw_size) as usize)
            .ok_or("the .palm section runs past the file")?;
        let mut section = raw.to_vec();
        section.resize(sec.virtual_size.max(sec.raw_size) as usize, 0);
        let hook_len = report.trampoline.map_or(5, |t| (t.relocated as usize).max(5));
        let hook_old = pe.bytes(&exe, report.hook_site, hook_len).map_err(|e| e.0)?.to_vec();
        let hook_new = out_pe.bytes(&out, report.hook_site, hook_len).map_err(|e| e.0)?.to_vec();
        say!("linked {} mod(s): {} bytes, hook at {:#x}", report.mods.len(), section.len(), report.hook_site);
        Ok(Link {
            image_base: pe.image_base,
            size_of_image: pe.size_of_image,
            section_rva: sec.virtual_address,
            section,
            relocs: report.new_relocs,
            hook_site: report.hook_site,
            hook_old,
            hook_new,
        })
    }

    fn read(process: HANDLE, at: usize, len: usize) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; len];
        let mut got = 0usize;
        let ok = unsafe { ReadProcessMemory(process, at as *const c_void, buf.as_mut_ptr().cast(), len, &mut got) };
        (ok != 0 && got == len).then_some(buf)
    }

    fn write(process: HANDLE, at: usize, data: &[u8]) -> bool {
        let mut put = 0usize;
        let ok = unsafe { WriteProcessMemory(process, at as *const c_void, data.as_ptr().cast(), data.len(), &mut put) };
        ok != 0 && put == data.len()
    }

    fn query(process: HANDLE, at: usize) -> Option<MEMORY_BASIC_INFORMATION> {
        let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        let n = unsafe { VirtualQueryEx(process, at as *const c_void, &mut m, size_of::<MEMORY_BASIC_INFORMATION>()) };
        (n != 0).then_some(m)
    }

    fn u32_at(b: &[u8], o: usize) -> u32 {
        b.get(o..o + 4).map_or(0, |s| u32::from_le_bytes(s.try_into().unwrap()))
    }

    fn find_image(process: HANDLE, timestamp: u32, size_of_image: u32) -> Option<usize> {
        let mut at = 0usize;
        while let Some(m) = query(process, at) {
            let base = m.BaseAddress as usize;
            let readable = m.State == MEM_COMMIT && m.Protect & (PAGE_GUARD | PAGE_NOACCESS) == 0 && m.Protect != 0;
            if readable && m.AllocationBase as usize == base && m.RegionSize >= 0x1000 {
                if let Some(h) = read(process, base, 0x400) {
                    let nt = u32_at(&h, 0x3C) as usize;
                    if h.starts_with(b"MZ")
                        && h.get(nt..nt + 4) == Some(b"PE\0\0".as_slice())
                        && u32_at(&h, nt + 8) == timestamp
                        && u32_at(&h, nt + 24 + 56) == size_of_image
                    {
                        return Some(base);
                    }
                }
            }
            let next = base.wrapping_add(m.RegionSize);
            if next <= at {
                break;
            }
            at = next;
        }
        None
    }

    fn command_line(process: HANDLE) -> Option<String> {
        type Query = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;
        let query: Query = unsafe {
            let ntdll = GetModuleHandleW(windows_sys::core::w!("ntdll.dll"));
            core::mem::transmute(GetProcAddress(ntdll, c"NtQueryInformationProcess".as_ptr().cast())?)
        };
        let mut buf = vec![0u64; 8192];
        let mut got = 0u32;
        let status = unsafe { query(process, 60, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut got) };
        if status < 0 {
            return None;
        }
        let bytes: &[u8] = unsafe { core::slice::from_raw_parts(buf.as_ptr().cast(), buf.len() * 8) };
        let len = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
        let ptr = u64::from_le_bytes(bytes[8..16].try_into().ok()?) as usize;
        let start = ptr.checked_sub(buf.as_ptr() as usize)?;
        let text = bytes.get(start..start + len)?;
        let wide: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(String::from_utf16_lossy(&wide))
    }

    fn game_from_command_line(process: HANDLE) -> Option<std::path::PathBuf> {
        let line = command_line(process)?;
        let mut args = Vec::new();
        let (mut cur, mut quoted) = (String::new(), false);
        for c in line.chars() {
            match c {
                '"' => quoted = !quoted,
                ' ' | '\t' if !quoted => {
                    if !cur.is_empty() {
                        args.push(std::mem::take(&mut cur));
                    }
                }
                _ => cur.push(c),
            }
        }
        if !cur.is_empty() {
            args.push(cur);
        }
        args.into_iter()
            .skip(1)
            .map(std::path::PathBuf::from)
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && p.is_absolute())
            .find(|p| palmetto_patch::find::validate_game(p).is_ok())
    }

    fn processes() -> Vec<(u32, String)> {
        let mut all = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return all;
            }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e);
            while ok != 0 {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                all.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
                ok = Process32NextW(snap, &mut e);
            }
            CloseHandle(snap);
        }
        all
    }

    fn wait_for_game(timestamp: u32, size_of_image: u32, until: Option<Instant>) -> Option<(u32, HANDLE, usize)> {
        let me = std::process::id();
        loop {
            let mut list = processes();
            list.retain(|(pid, _)| *pid != me && *pid > 4);
            list.sort_by_key(|(_, name)| !name.to_ascii_lowercase().contains("victory"));
            for (pid, _) in list {
                let p = unsafe { OpenProcess(PROCESS_ALL_ACCESS, 0, pid) };
                if p.is_null() {
                    continue;
                }
                if let Some(base) = find_image(p, timestamp, size_of_image) {
                    return Some((pid, p, base));
                }
                unsafe { CloseHandle(p) };
            }
            if until.is_some_and(|u| Instant::now() > u) {
                return None;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    fn place(process: HANDLE, base: usize, link: &Link) -> Result<usize, String> {
        const GRAIN: usize = 0x1_0000;
        let size = link.section.len();
        let mut at = (base + link.section_rva as usize).next_multiple_of(GRAIN);
        let limit = base + 0x6000_0000;
        while at + size < limit {
            let Some(m) = query(process, at) else { break };
            let end = m.BaseAddress as usize + m.RegionSize;
            if m.State == MEM_FREE && end >= at + size {
                return Ok(at);
            }
            at = end.next_multiple_of(GRAIN);
        }
        Err("no free memory near the game for the trainer; nothing was changed".into())
    }

    fn is_older_hook(now: &[u8], site: usize, base: usize, link: &Link) -> bool {
        now.len() >= 5 && now[0] == 0xE9 && {
            let rel = i32::from_le_bytes(now[1..5].try_into().unwrap()) as i64;
            let to = (site as i64 + 5 + rel) as usize;
            to >= base + link.size_of_image as usize
        }
    }

    fn alive(process: HANDLE) -> bool {
        let mut code = 0u32;
        unsafe { GetExitCodeProcess(process, &mut code) != 0 && code == 259  }
    }

    fn wait_ready(process: HANDLE, base: usize, link: &Link) -> Result<(), String> {
        let site = base + link.hook_site as usize;
        let until = Instant::now() + Duration::from_secs(15 * 60);
        let mut said = false;
        loop {
            if !alive(process) {
                return Err("the game closed before Palmetto went in; nothing was changed".into());
            }
            if let Some(now) = read(process, site, link.hook_old.len()) {
                if now == link.hook_old || is_older_hook(&now, site, base, link) {
                    if said {
                        std::thread::sleep(Duration::from_secs(3));
                    }
                    return Ok(());
                }
            }
            if !said {
                say!("the game is still starting; Palmetto goes in once its code is ready...");
                said = true;
            }
            if Instant::now() > until {
                return Err("the game's code at the hook never became what this game version has; nothing was changed".into());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    fn inject(process: HANDLE, base: usize, link: &Link) -> Result<String, String> {
        let site = base + link.hook_site as usize;
        let now = read(process, site, link.hook_new.len()).ok_or("cannot read the game's code")?;
        if now != link.hook_old {
            let older = is_older_hook(&now, site, base, link);
            if !older {
                return Err("the game's code at the hook is not what this game version should have; nothing was changed".into());
            }
            say!("an older Palmetto is in this game: replacing it (unload it from its menu first for a clean switch)");
        }
        let at = base + link.section_rva as usize;
        let mut section = link.section.clone();
        let delta = (base as u64).wrapping_sub(link.image_base);
        for &r in &link.relocs {
            let o = (r - link.section_rva) as usize;
            let v = u64::from_le_bytes(section[o..o + 8].try_into().unwrap());
            section[o..o + 8].copy_from_slice(&v.wrapping_add(delta).to_le_bytes());
        }
        let got = unsafe {
            VirtualAllocEx(process, at as *const c_void, section.len(), MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE)
        };
        if got as usize != at {
            return Err(format!("could not get memory at {at:#x} in the game; nothing was changed"));
        }
        if !write(process, at, &section) {
            return Err("could not write the trainer into the game's memory".into());
        }
        say!("trainer written at {at:#x} ({} bytes, {} pointers rebased)", section.len(), link.relocs.len());
        write_code(process, site, &link.hook_new)?;
        Ok("Palmetto is in the game. Open the menu with F4 or RB + D-pad left.".into())
    }

    fn write_code(process: HANDLE, site: usize, bytes: &[u8]) -> Result<(), String> {
        let pid = unsafe { GetProcessId(process) };
        let len = bytes.len();
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            let threads = suspend_all(pid);
            let inside = threads.iter().any(|&t| rip(t).is_some_and(|r| r > site && r < site + len));
            if !inside {
                let mut old = 0u32;
                let ok = unsafe { VirtualProtectEx(process, site as *const c_void, len, PAGE_EXECUTE_READWRITE, &mut old) != 0 }
                    && write(process, site, bytes);
                unsafe {
                    let mut tmp = 0u32;
                    if old != 0 {
                        VirtualProtectEx(process, site as *const c_void, len, old, &mut tmp);
                    }
                    FlushInstructionCache(process, site as *const c_void, len);
                }
                resume_all(threads);
                return if ok { Ok(()) } else { Err("could not write the hook into the game's code".into()) };
            }
            resume_all(threads);
            if Instant::now() > until {
                return Err("a game thread stayed inside the hooked code; try again".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn suspend_all(pid: u32) -> Vec<HANDLE> {
        let me = unsafe { GetCurrentThreadId() };
        let mut out = Vec::with_capacity(4096);
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snap == INVALID_HANDLE_VALUE {
                return out;
            }
            let mut e: THREADENTRY32 = std::mem::zeroed();
            e.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut ok = Thread32First(snap, &mut e);
            while ok != 0 {
                if e.th32OwnerProcessID == pid && e.th32ThreadID != me && out.len() < out.capacity() {
                    let t = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, e.th32ThreadID);
                    if !t.is_null() {
                        if SuspendThread(t) != u32::MAX {
                            out.push(t);
                        } else {
                            CloseHandle(t);
                        }
                    }
                }
                ok = Thread32Next(snap, &mut e);
            }
            CloseHandle(snap);
        }
        out
    }

    fn resume_all(threads: Vec<HANDLE>) {
        for t in threads {
            unsafe {
                ResumeThread(t);
                CloseHandle(t);
            }
        }
    }

    fn rip(thread: HANDLE) -> Option<usize> {
        let mut c: CONTEXT = unsafe { std::mem::zeroed() };
        c.ContextFlags = CONTEXT_CONTROL_AMD64;
        (unsafe { GetThreadContext(thread, &mut c) } != 0).then_some(c.Rip as usize)
    }
}
