use alloc::string::String;
use alloc::vec::Vec;

use crate::Game;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeStats {
    pub name: String,
    pub count: u64,
    pub total_us: u64,
    pub min_us: u64,
    pub max_us: u64,
}

impl ScopeStats {
    pub fn mean_us(&self) -> u64 {
        self.total_us.checked_div(self.count).unwrap_or(0)
    }
}

#[derive(Default)]
pub(crate) struct Profiler {
    scopes: Vec<ScopeStats>,
    pub(crate) report_ms: u64,
    pub(crate) actions: bool,
    last_report: u64,
}

impl Profiler {
    pub(crate) fn add(&mut self, name: &str, us: u64) {
        let s = match self.scopes.iter_mut().position(|s| s.name == name) {
            Some(i) => &mut self.scopes[i],
            None => {
                self.scopes.push(ScopeStats {
                    name: name.into(),
                    min_us: u64::MAX,
                    ..ScopeStats::default()
                });
                self.scopes.last_mut().unwrap_or_else(|| unreachable!())
            }
        };
        s.count += 1;
        s.total_us += us;
        s.min_us = s.min_us.min(us);
        s.max_us = s.max_us.max(us);
    }

    pub(crate) fn take(&mut self) -> Vec<ScopeStats> {
        let mut v = core::mem::take(&mut self.scopes);
        v.sort_by(|a, b| b.total_us.cmp(&a.total_us).then_with(|| a.name.cmp(&b.name)));
        v
    }

    pub(crate) fn due(&mut self, now: u64) -> bool {
        if self.report_ms == 0 || self.scopes.is_empty() {
            return false;
        }
        if self.last_report == 0 {
            self.last_report = now;
            return false;
        }
        if now.saturating_sub(self.last_report) < self.report_ms {
            return false;
        }
        self.last_report = now;
        true
    }
}

pub fn format_report(scopes: &[ScopeStats]) -> Vec<String> {
    let mut out = Vec::with_capacity(scopes.len() + 1);
    out.push(alloc::format!("profile: {} scope(s) (count, total, mean, min, max; ms)", scopes.len()));
    let ms = |us: u64| alloc::format!("{}.{:03}", us / 1000, us % 1000);
    for s in scopes {
        out.push(alloc::format!(
            "profile: {:<28} {:>6} {:>10} {:>9} {:>9} {:>9}",
            s.name,
            s.count,
            ms(s.total_us),
            ms(s.mean_us()),
            ms(if s.count == 0 { 0 } else { s.min_us }),
            ms(s.max_us)
        ));
    }
    out
}

#[must_use = "the scope is timed until this value is dropped"]
pub struct Scope<'g> {
    g: &'g Game<'g>,
    name: &'g str,
    start_us: u64,
}

impl Drop for Scope<'_> {
    fn drop(&mut self) {
        let us = now_us().saturating_sub(self.start_us);
        if let Ok(mut s) = self.g.state.try_borrow_mut() {
            s.profiler.add(self.name, us);
        }
    }
}

#[cfg(not(test))]
pub(crate) fn now_us() -> u64 {
    palmetto_rt::sys::now_us()
}

#[cfg(test)]
pub(crate) fn now_us() -> u64 {
    0
}

impl Game<'_> {
    pub fn profile<'a>(&'a self, name: &'a str) -> Scope<'a> {
        Scope { g: self, name, start_us: now_us() }
    }

    pub fn time<R>(&self, name: &str, f: impl FnOnce() -> R) -> R {
        let _s = self.profile(name);
        f()
    }

    pub fn record_time(&self, name: &str, us: u64) {
        self.state.borrow_mut().profiler.add(name, us);
    }

    pub fn take_profile(&self) -> Vec<ScopeStats> {
        self.state.borrow_mut().profiler.take()
    }

    pub fn log_profile(&self) {
        for line in format_report(&self.take_profile()) {
            crate::log!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_add_up_and_sort() {
        let mut p = Profiler::default();
        p.add("a", 10);
        p.add("b", 500);
        p.add("a", 30);
        let r = p.take();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].name, "b");
        assert_eq!((r[1].count, r[1].total_us, r[1].min_us, r[1].max_us, r[1].mean_us()), (2, 40, 10, 30, 20));
        assert!(p.take().is_empty(), "taking resets");
        let lines = format_report(&r);
        assert_eq!(lines.len(), 3);
        assert!(lines[1].contains("b") && lines[1].contains("0.500"), "{}", lines[1]);
    }

    #[test]
    fn periodic_reports() {
        let mut p = Profiler { report_ms: 1000, ..Profiler::default() };
        assert!(!p.due(5), "nothing measured");
        p.add("x", 1);
        assert!(!p.due(10), "first call starts the period");
        assert!(!p.due(900));
        assert!(p.due(1010));
        assert!(!p.due(1500));
    }
}
