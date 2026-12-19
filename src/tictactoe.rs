//! Offline 3×3 noughts and crosses. Cell indexes are row-major, 0 through 8.
//! No I/O, clock, random source, threads or persistent/cross-tab state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    X,
    O,
}
impl Mark {
    fn opponent(self) -> Self {
        match self {
            Self::X => Self::O,
            Self::O => Self::X,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    InProgress,
    Win(Mark),
    Draw,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Game {
    cells: [Option<Mark>; 9],
    reply: Option<usize>,
    round: u8,
}
const LINES: [[usize; 3]; 8] = [
    [0, 1, 2],
    [3, 4, 5],
    [6, 7, 8],
    [0, 3, 6],
    [1, 4, 7],
    [2, 5, 8],
    [0, 4, 8],
    [2, 4, 6],
];
// Only a tie-break between moves of equal game-theoretic value.
const ORDER: [usize; 9] = [4, 0, 2, 6, 8, 1, 3, 5, 7];
fn winning(cells: &[Option<Mark>; 9]) -> Option<([usize; 3], Mark)> {
    LINES.into_iter().find_map(|line| {
        let [a, b, c] = line;
        let mark = cells[a]?;
        (cells[b] == Some(mark) && cells[c] == Some(mark)).then_some((line, mark))
    })
}
fn result(cells: &[Option<Mark>; 9]) -> Outcome {
    if let Some((_, mark)) = winning(cells) {
        Outcome::Win(mark)
    } else if cells.iter().all(Option::is_some) {
        Outcome::Draw
    } else {
        Outcome::InProgress
    }
}
// Negamax with alpha-beta pruning. Terminal scores reward earlier wins and,
// when necessary, delay an unavoidable loss. Search always reaches a terminal
// board, rather than relying on a positional heuristic or a response script.
fn value(cells: &mut [Option<Mark>; 9], turn: Mark, mut alpha: i8, beta: i8) -> i8 {
    match result(cells) {
        Outcome::Win(who) => {
            let n = 10 + cells.iter().filter(|x| x.is_none()).count() as i8;
            return if who == turn { n } else { -n };
        }
        Outcome::Draw => return 0,
        Outcome::InProgress => {}
    }
    let mut best = -30;
    for cell in ORDER {
        if cells[cell].is_some() {
            continue;
        }
        cells[cell] = Some(turn);
        let score = -value(cells, turn.opponent(), -beta, -alpha);
        cells[cell] = None;
        best = best.max(score);
        alpha = alpha.max(score);
        if alpha >= beta {
            break;
        }
    }
    best
}
// Eight rotations/reflections of the same stable tie-break. They affect only
// moves with identical search scores; they do not randomize or weaken play.
fn rotated_cell(cell: usize, round: u8) -> usize {
    let (mut row, mut col) = (cell / 3, cell % 3);
    if round & 4 != 0 {
        std::mem::swap(&mut row, &mut col);
    }
    for _ in 0..round % 4 {
        (row, col) = (col, 2 - row);
    }
    row * 3 + col
}
fn reply(cells: &mut [Option<Mark>; 9], round: u8) -> Option<usize> {
    if result(cells) != Outcome::InProgress {
        return None;
    }
    let mut chosen = None;
    let mut best = -30;
    for base in ORDER {
        let cell = rotated_cell(base, round);
        if cells[cell].is_none() {
            cells[cell] = Some(Mark::O);
            let score = -value(cells, Mark::X, -30, -best);
            cells[cell] = None;
            if score > best {
                best = score;
                chosen = Some(cell);
            }
        }
    }
    chosen
}
impl Game {
    /// Start another round with a different preference among equally strong
    /// replies. Private to this set of rounds; no profile state or entropy.
    pub fn restart(&mut self) {
        let round = (self.round + 1) % 8;
        *self = Self {
            round,
            ..Self::default()
        };
    }
    pub fn board(&self) -> [Option<Mark>; 9] {
        self.cells
    }
    pub fn outcome(&self) -> Outcome {
        result(&self.cells)
    }
    pub fn winning_line(&self) -> Option<[usize; 3]> {
        winning(&self.cells).map(|x| x.0)
    }
    pub fn last_reply(&self) -> Option<usize> {
        self.reply
    }
    /// A valid click plays X and, unless already finished, one optimal O move.
    /// Invalid/occupied/finished cells leave the entire game unchanged.
    pub fn play(&mut self, cell: usize) -> bool {
        if cell >= 9 || self.cells[cell].is_some() || self.outcome() != Outcome::InProgress {
            return false;
        }
        self.cells[cell] = Some(Mark::X);
        self.reply = reply(&mut self.cells, self.round);
        if let Some(i) = self.reply {
            self.cells[i] = Some(Mark::O);
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_possible_human_line_versus_the_shipped_opponent_is_safe() {
        fn visit(game: Game, leaves: &mut [usize; 2], positions: &mut usize) {
            *positions += 1;
            match game.outcome() {
                Outcome::Win(Mark::X) => panic!("human found a winning line: {:?}", game.board()),
                Outcome::Win(Mark::O) => {
                    leaves[0] += 1;
                    assert!(game.winning_line().is_some());
                }
                Outcome::Draw => {
                    leaves[1] += 1;
                    assert!(game.winning_line().is_none());
                }
                Outcome::InProgress => {
                    for i in 0..9 {
                        if game.board()[i].is_none() {
                            let mut next = game;
                            assert!(next.play(i));
                            visit(next, leaves, positions);
                        }
                    }
                }
            }
        }
        let mut leaves = [0; 2];
        let mut nodes = 0;
        visit(Game::default(), &mut leaves, &mut nodes);
        assert!(leaves[0] > 0 && leaves[1] > 0 && nodes > 100);
        println!(
            "All player branches: {nodes} positions; {} bot wins, {} draws, 0 player wins",
            leaves[0], leaves[1]
        );
    }
    #[test]
    fn rejects_invalid_occupied_and_terminal_clicks_without_consuming_a_turn() {
        let mut g = Game::default();
        let fresh = g;
        assert!(!g.play(9));
        assert_eq!(g, fresh);
        assert!(g.play(0));
        assert_eq!(g.last_reply(), Some(4));
        let placed = g;
        assert!(!g.play(0));
        assert!(!g.play(4));
        assert_eq!(g, placed);
        let fork = Game {
            cells: [
                Some(Mark::X),
                None,
                None,
                None,
                Some(Mark::O),
                None,
                None,
                None,
                None,
            ],
            reply: Some(4),
            ..Game::default()
        };
        let mut fork2 = fork;
        assert!(fork2.play(8));
        assert!([1, 3, 5, 7].contains(&fork2.last_reply().unwrap()));
        let mut t = [
            Some(Mark::X),
            Some(Mark::X),
            None,
            Some(Mark::O),
            Some(Mark::O),
            None,
            None,
            None,
            None,
        ];
        assert_eq!(reply(&mut t, 0), Some(5));
        t[5] = Some(Mark::O);
        let mut finished = Game {
            cells: t,
            reply: Some(5),
            ..Game::default()
        };
        let before = finished;
        assert!(!finished.play(8));
        assert_eq!(finished, before);
        assert_eq!(finished.winning_line(), Some([3, 4, 5]));
    }
    #[test]
    fn all_eight_tie_breaks_are_isometries_and_replays_vary_without_state_leak() {
        let mut game = Game::default();
        let other = Game::default();
        let mut orders = std::collections::BTreeSet::new();
        let mut replies = std::collections::BTreeSet::new();
        for r in 0..8 {
            let perm = std::array::from_fn::<_, 9, _>(|i| rotated_cell(i, r));
            let all: std::collections::BTreeSet<_> = perm.iter().copied().collect();
            assert_eq!(all, (0..9).collect());
            assert_eq!(perm[4], 4);
            assert!(orders.insert(perm));
            for line in LINES {
                let mut mapped = line.map(|i| perm[i]);
                mapped.sort();
                assert!(LINES.iter().any(|l| {
                    let mut t = *l;
                    t.sort();
                    t == mapped
                }));
            }
            assert!(game.play(4));
            let o = game.last_reply().unwrap();
            assert!([0, 2, 6, 8].contains(&o));
            replies.insert(o);
            game.restart();
            assert_eq!(game.outcome(), Outcome::InProgress);
            assert!(game.board().iter().all(Option::is_none));
            assert_eq!(game.last_reply(), None);
        }
        assert_eq!(game, other);
        assert_eq!(replies.len(), 4);
    }
    #[test]
    fn winning_lines_and_reset_are_independent() {
        for line in LINES {
            let mut cells = [None; 9];
            for i in line {
                cells[i] = Some(Mark::X)
            }
            assert_eq!(winning(&cells), Some((line, Mark::X)));
        }
        let mut a = Game::default();
        let b = a;
        assert!(a.play(1));
        assert_eq!(b.outcome(), Outcome::InProgress);
        assert!(b.board().iter().all(Option::is_none));
    }
}

#[cfg(test)]
mod oracle;
