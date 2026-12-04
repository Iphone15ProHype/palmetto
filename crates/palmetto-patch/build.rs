use std::path::PathBuf;

fn embed(env: &str, default: &str, cfg: &str, path_var: &str) {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let path = std::env::var(env).map(PathBuf::from).unwrap_or_else(|_| manifest.join(default));
    println!("cargo::rerun-if-env-changed={env}");
    println!("cargo::rerun-if-changed={}", path.display());
    println!("cargo::rustc-check-cfg=cfg({cfg})");
    if path.exists() {
        println!("cargo::rustc-cfg={cfg}");
        println!("cargo::rustc-env={path_var}={}", path.canonicalize().unwrap().display());
    }
}

fn main() {
    embed(
        "PALMETTO_DEFAULT_MOD",
        "../../mods/examples/trainer/target/x86_64-pc-windows-msvc/release/palmetto_trainer.dll",
        "palmetto_default_mod",
        "PALMETTO_DEFAULT_MOD_PATH",
    );
    embed(
        "PALMETTO_DEFAULT_CONFIG",
        "../../mods/examples/trainer/palmetto.toml",
        "palmetto_default_config",
        "PALMETTO_DEFAULT_CONFIG_PATH",
    );
}
