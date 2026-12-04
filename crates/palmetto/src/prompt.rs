use alloc::boxed::Box;
use alloc::string::{String, ToString};

use crate::menu::{Event, Menu, Page, Row, MAX_SEARCH};
use crate::{Error, Game, Result};

pub(crate) type DoneFn = Box<dyn FnOnce(&Game<'_>, Option<String>) -> Result<()>>;

pub(crate) struct Request {
    pub(crate) title: String,
    pub(crate) initial: String,
    pub(crate) done: DoneFn,
}

const PAGE: u32 = 0xA5;
const OK_ROW: usize = 0;

pub(crate) struct Prompt {
    text: String,
    done: Option<DoneFn>,
}

impl Prompt {
    pub(crate) fn open(r: Request) -> (Self, Page) {
        let text: String = r.initial.chars().take(MAX_SEARCH).collect();
        let mut page = Page::new(PAGE, r.title, rows(&text));
        page.search = Some(text.clone());
        (Self { text, done: Some(r.done) }, page)
    }

    pub(crate) fn event(&mut self, menu: &mut Menu, event: Event) -> Option<Option<String>> {
        match event {
            Event::Search { text, .. } => {
                self.text = text;
                if let Some(p) = menu.page_mut() {
                    p.set_rows(rows(&self.text));
                }
                None
            }
            Event::Selected { row, .. } => {
                menu.close();
                Some((row == OK_ROW).then(|| self.text.clone()))
            }
            Event::Closed => Some(None),
            Event::Toggled { .. } => None,
        }
    }

    pub(crate) fn finish(&mut self, g: &Game<'_>, answer: Option<String>) {
        if let Some(done) = self.done.take() {
            if let Err(e) = done(g, answer) {
                crate::log!("text prompt: the answer's handler failed: {e}");
            }
        }
    }
}

fn rows(text: &str) -> alloc::vec::Vec<Row> {
    alloc::vec![
        Row::action("OK").detail(text.to_string()).description("Enter accepts"),
        Row::action("Cancel").description("Escape cancels"),
    ]
}

impl Game<'_> {
    pub fn ask_text<F>(&self, title: &str, initial: &str, done: F) -> Result<()>
    where
        F: FnOnce(&Game<'_>, Option<String>) -> Result<()> + 'static,
    {
        let mut s = self.state.borrow_mut();
        if s.prompt_request.is_some() || s.prompt_open {
            return Err(Error::Busy);
        }
        s.prompt_request = Some(Request {
            title: title.to_string(),
            initial: initial.to_string(),
            done: Box::new(done),
        });
        Ok(())
    }
}

impl Game<'_> {
    pub fn text_prompt_open(&self) -> bool {
        let s = self.state.borrow();
        s.prompt_request.is_some() || s.prompt_open
    }

    pub fn cancel_text_prompt(&self) -> bool {
        let mut s = self.state.borrow_mut();
        if let Some(r) = s.prompt_request.take() {
            drop(s);
            if let Err(e) = (r.done)(self, None) {
                crate::log!("text prompt: the answer's handler failed: {e}");
            }
            return true;
        }
        if s.prompt_open {
            s.prompt_cancel = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::Input;

    fn req() -> Request {
        Request {
            title: "Name".into(),
            initial: "ho".into(),
            done: Box::new(|_, _| Ok(())),
        }
    }

    #[test]
    fn typing_and_accepting() {
        let (mut p, page) = Prompt::open(req());
        assert_eq!(page.search.as_deref(), Some("ho"));
        let mut m = Menu::new();
        m.open(page);
        let e = m.input(Input::Char('m')).unwrap();
        assert_eq!(p.event(&mut m, e), None);
        let e = m.input(Input::Char('e')).unwrap();
        assert_eq!(p.event(&mut m, e), None);
        assert_eq!(m.page().unwrap().rows[0].detail, "home");
        let e = m.input(Input::Select).unwrap();
        assert_eq!(p.event(&mut m, e), Some(Some("home".into())));
        assert!(!m.is_open());
    }

    #[test]
    fn cancelling() {
        let (mut p, page) = Prompt::open(req());
        let mut m = Menu::new();
        m.open(page);
        m.input(Input::Down);
        let e = m.input(Input::Select).unwrap();
        assert_eq!(p.event(&mut m, e), Some(None));
        let (mut p, page) = Prompt::open(req());
        let mut m = Menu::new();
        m.open(page);
        assert_eq!(p.event(&mut m, Event::Closed), Some(None));
    }
}
