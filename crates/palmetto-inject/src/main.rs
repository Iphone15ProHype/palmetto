// Palmetto by Ipontech, built on Z-ROX. GPL-3.0-or-later with an attribution term (GPLv3 7(b)):
// copies and modified versions must keep these credits; see README.md, "License".

#[cfg(not(windows))]
fn main() {
    eprintln!("Palmetto runs on Windows only");
}

#[cfg(windows)]
fn main() {
    let has = |flag: &str| std::env::args().skip(1).any(|a| a.eq_ignore_ascii_case(flag));
    let auto = has("--auto");
    let result = if has("--remove") { win::remove(has("--purge")) } else { win::run(auto) };
    let code = match result {
        Ok(msg) => {
            println!("\n{msg}");
            0
        }
        Err(e) => {
            println!("\nPalmetto: {e}");
            1
        }
    };
    if !auto {
        println!("\n(this window closes in 10 seconds)");
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
    std::process::exit(code);
}

#[cfg(windows)]
use palmetto_inject::win;
