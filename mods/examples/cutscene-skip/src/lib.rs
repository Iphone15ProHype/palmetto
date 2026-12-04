#![no_std]

extern crate alloc;

use palmetto::schedule::Flow;
use palmetto::{Game, Key, Mod, Result};

palmetto::register!(register);

fn register(m: &mut Mod) {
    m.description("Skip cutscenes with a key, or automatically.");
    m.action("skip_cutscene", Key::Backspace, |g| {
        if g.skip_cutscene()? {
            g.notify("Cutscene skipped")
        } else if g.cutscene_active() {
            g.notify("This cutscene can't be skipped yet")
        } else {
            g.notify("No cutscene playing")
        }
    });
    if m.setting_bool("auto") == Some(true) {
        let delay = m.setting_u64("delay_ms").unwrap_or(2000);
        m.on_start(move |g| {
            let mut since: Option<u64> = None;
            g.every(500, move |g| auto_skip(g, &mut since, delay));
            Ok(())
        });
    }
}

fn auto_skip(g: &Game<'_>, since: &mut Option<u64>, delay: u64) -> Result<Flow> {
    if !g.cutscene_active() {
        *since = None;
        return Ok(Flow::Continue);
    }
    let now = g.now_ms();
    let start = *since.get_or_insert(now);
    if now.saturating_sub(start) >= delay && g.skip_cutscene()? {
        *since = None;
    }
    Ok(Flow::Continue)
}
