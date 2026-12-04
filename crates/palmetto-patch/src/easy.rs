use palmetto_rt::config::Config;

#[cfg(palmetto_default_mod)]
pub fn default_mod() -> Option<&'static [u8]> {
    Some(include_bytes!(env!("PALMETTO_DEFAULT_MOD_PATH")))
}
#[cfg(not(palmetto_default_mod))]
pub fn default_mod() -> Option<&'static [u8]> {
    None
}

#[cfg(palmetto_default_config)]
const DEFAULT_CONFIG: Option<&str> = Some(include_str!(env!("PALMETTO_DEFAULT_CONFIG_PATH")));
#[cfg(not(palmetto_default_config))]
const DEFAULT_CONFIG: Option<&str> = None;

pub fn merge_config(cfg: &mut Config, text: &str, from: &str) -> Result<(), String> {
    let (c, problems) = Config::parse(text);
    if let Some(p0) = problems.first() {
        return Err(format!("{from}: {p0}"));
    }
    cfg.merge(c);
    Ok(())
}

pub fn default_config() -> Result<Config, String> {
    let mut c = Config::default();
    if let Some(text) = DEFAULT_CONFIG {
        merge_config(&mut c, text, "built-in settings")?;
    }
    Ok(c)
}
