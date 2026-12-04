#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod kbm;
mod kbm_prompts;

use palmetto::Mod;

palmetto::register!(register);

fn is_disabled_str(s: &str) -> bool {
    let t = s.trim();
    t == "0" || t.eq_ignore_ascii_case("false") || t.eq_ignore_ascii_case("off")
}

fn is_enabled_str(s: &str) -> bool {
    let t = s.trim();
    t == "1" || t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("on")
}

fn register(m: &mut Mod) {
    m.description("Native semantic Keyboard & Mouse controls and dynamic K&M button prompts.")
        .author("Palmetto");

    let env_kbm = palmetto::host::env_var("PALMETTO_KBM");
    let env_layout = palmetto::host::env_var("PALMETTO_KBM_LAYOUT");
    let env_prompts = palmetto::host::env_var("PALMETTO_KBM_PROMPTS");
    let env_trace = palmetto::host::env_var("PALMETTO_KBM_TRACE");

    let kbm_disabled = env_kbm.as_deref().is_some_and(is_disabled_str)
        || m.setting("enabled").is_some_and(is_disabled_str);
    if kbm_disabled {
        palmetto::log!("kbm            disabled");
        return;
    }

    let layout = env_layout
        .as_deref()
        .or_else(|| m.setting("layout"))
        .map(kbm::Layout::parse)
        .unwrap_or_default();

    let mut bindings = kbm::KeyBindings::for_layout(layout);
    bindings.apply_settings(|key| m.setting(key));

    let trace = env_trace.as_deref().is_some_and(is_enabled_str)
        || m.setting("trace").is_some_and(is_enabled_str);

    let prompts_enabled = !env_prompts.as_deref().is_some_and(is_disabled_str)
        && !m.setting("prompts").is_some_and(is_disabled_str);

    let base = palmetto::hooks::game_base();
    let size = palmetto::hooks::game_size();
    if base == 0 || size == 0 {
        return;
    }

    if let Err(e) = unsafe { kbm::install(base, size, bindings, trace) } {
        palmetto::log!("kbm            not installed: {e}");
    }

    if prompts_enabled {
        if let Err(e) = unsafe { kbm_prompts::install(base, size) } {
            palmetto::log!("kbm prompts    not installed: {e}");
        }
    } else {
        palmetto::log!("kbm prompts    disabled");
    }
}
