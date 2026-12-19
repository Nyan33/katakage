//! A native browser route. Boards are transient UI state keyed by the tab ID.
use super::*;
use katakage::tictactoe::{Mark, Outcome};
use slint::Model;

impl App {
    pub(super) fn game_active(&self) -> bool {
        self.standalone_name.is_none() && self.browser.active().place() == &Place::TicTacToe
    }

    /// The same local command is used by the typed address and by a verified
    /// OS offline entry. This accepts no URL, path, or external data.
    pub(super) fn open_tictactoe(&mut self) {
        if self.standalone_name.is_none() {
            self.offline_games.remove(&self.browser.active().id);
            self.nav(model::TIC_TAC_TOE, false);
        }
    }

    /// Only actual address-bar submissions call this method. Local search,
    /// document links and standalone windows retain the ordinary route rules.
    pub(super) fn submit_address_bar(&mut self, raw: &str) {
        #[cfg(feature = "https-lab")]
        {
            self.cancel_https();
            if self.try_https_address(raw) {
                return;
            }
        }
        self.apply_typed_address(raw, offline_game::observed);
    }

    /// Keep the system query lazy and limited to explicitly typed external
    /// addresses. The only production caller always supplies the real OS reader.
    pub(super) fn apply_typed_address(
        &mut self,
        raw: &str,
        observe: impl FnOnce() -> offline_game::Connectivity,
    ) {
        if raw.trim() == model::TIC_TAC_TOE {
            self.open_tictactoe();
        } else if offline_game::fallback_for(raw, false, self.standalone_name.is_some(), observe) {
            self.open_tictactoe();
            if self.game_active() {
                self.offline_games.insert(self.browser.active().id);
                if let Some(u) = self.ui.upgrade() {
                    self.sync_game(&u);
                }
            }
        } else {
            self.nav(raw, false);
        }
    }

    pub(super) fn sync_game(&mut self, u: &ShellWindow) {
        let visible = self.game_active();
        if visible {
            if !u.get_game_visible() {
                u.set_page_semantics(rows(vec![]));
                u.set_page_image(slint::Image::default());
            }
            let g = self.games.entry(self.browser.active().id).or_default();
            let outcome = g.outcome();
            let finished = !matches!(outcome, Outcome::InProgress);
            let line = g.winning_line();
            let last = g.last_reply();
            let mut cells = Vec::with_capacity(9);
            for (i, mark) in g.board().into_iter().enumerate() {
                let (glyph, name) = match mark {
                    None => ("", "empty"),
                    Some(Mark::X) => ("X", "your X"),
                    Some(Mark::O) => ("O", "Katakage O"),
                };
                cells.push(GameSquare {
                    label: format!("Row {}, column {}: {name}", i / 3 + 1, i % 3 + 1).into(),
                    mark: glyph.into(),
                    playable: !finished && mark.is_none(),
                    winning: line.is_some_and(|win| win.contains(&i)),
                    last_reply: last == Some(i),
                });
            }
            // Keep the nine generated accessibility items stable across moves.
            let previous = u.get_game_squares();
            if previous.row_count() == cells.len() {
                for (i, cell) in cells.into_iter().enumerate() {
                    previous.set_row_data(i, cell);
                }
            } else {
                u.set_game_squares(rows(cells));
            }
            u.set_game_status(
                match outcome {
                    Outcome::InProgress => "Your turn (X)",
                    Outcome::Win(Mark::X) => "You win!",
                    Outcome::Win(Mark::O) => "Katakage wins",
                    Outcome::Draw => "Draw",
                }
                .into(),
            );
            u.set_game_finished(finished);
        }
        u.set_game_opened_offline(
            visible && self.offline_games.contains(&self.browser.active().id),
        );
        u.set_game_visible(visible);
    }

    pub(super) fn play_game(&mut self, index: i32) {
        if !self.game_active() || !self.panel.is_empty() || !(0..9).contains(&index) {
            return;
        }
        let g = self.games.entry(self.browser.active().id).or_default();
        if g.play(index as usize) {
            if let Some(u) = self.ui.upgrade() {
                self.sync_game(&u);
            }
        }
    }

    pub(super) fn restart_game(&mut self, u: &ShellWindow) {
        if !self.game_active() || !self.panel.is_empty() {
            return;
        }
        self.games
            .entry(self.browser.active().id)
            .or_default()
            .restart();
        self.sync_game(u);
        u.invoke_focus_game();
    }
}
