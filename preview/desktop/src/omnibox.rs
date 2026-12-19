//! Only enabled for direct typing. It never replaces unsubmitted input or sends remote queries.
use super::*;
#[derive(Default)]
pub(crate) struct Complete {
    pub list: Vec<model::Completion>,
    pub active: Option<usize>,
    pub source: i32,
}
impl App {
    pub(crate) fn edit_location(&mut self, raw: &str, source: i32) {
        #[cfg(feature = "https-lab")]
        self.note_web_draft_edit(source);
        self.complete = Complete {
            list: self.browser.completions(raw, self.builtin_catalog),
            active: None,
            source,
        };
        self.sync_completions();
    }
    pub(crate) fn reset_completions(&mut self) {
        self.complete = Default::default();
        self.sync_completions();
    }
    pub(crate) fn sync_completions(&self) {
        let Some(u) = self.ui.upgrade() else { return };
        u.set_completion_source(self.complete.source);
        u.set_completion_active(self.complete.active.map(|x| x as i32).unwrap_or(-1));
        u.set_completions(rows(
            self.complete
                .list
                .iter()
                .map(|c| CompletionRow {
                    title: c.title.as_str().into(),
                    address: c
                        .place
                        .address()
                        .strip_prefix(model::LOCAL)
                        .unwrap_or_default()
                        .into(),
                })
                .collect(),
        ));
    }
    pub(crate) fn step_completion(&mut self, back: bool) -> bool {
        let n = self.complete.list.len();
        if n == 0 {
            return false;
        }
        let i = match self.complete.active {
            None => {
                if back {
                    n - 1
                } else {
                    0
                }
            }
            Some(i) => {
                if back {
                    (i + n - 1) % n
                } else {
                    (i + 1) % n
                }
            }
        };
        self.complete.active = Some(i);
        if let Some(u) = self.ui.upgrade() {
            u.set_completion_active(i as i32);
        }
        true
    }
    pub(crate) fn accept_completion(&mut self, index: Option<usize>, raw: &str, source: i32) {
        let eligible = self.complete.source == source;
        let i = index.or_else(|| {
            if !eligible {
                return None;
            }
            self.complete.active.or_else(|| {
                // Plain language can select a title; explicit filenames always retain their own meaning.
                let q = raw.trim();
                ((!q.contains('.') && !q.contains('/') && !q.contains(':') && !q.starts_with('#'))
                    && !self.complete.list.is_empty())
                .then_some(0)
            })
        });
        let choice = if eligible {
            i.and_then(|i| self.complete.list.get(i))
                .map(|c| c.place.address())
        } else {
            None
        };
        self.reset_completions();
        let text = choice.as_deref().unwrap_or(raw);
        if !text.trim().is_empty() {
            if source == 1 && choice.is_none() {
                self.submit_address_bar(text);
            } else {
                self.nav(text, false);
            }
        }
    }
}
