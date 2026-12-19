//! Independent bitboard verifier: does not call the board evaluator, its line
//! table, search order, recursive scorer or outcome method from the game.
use super::{reply, Mark};
use std::collections::{HashMap, HashSet};
fn wins(bits: u16) -> bool {
    (0..3)
        .any(|n| ((bits >> (3 * n)) & 7) == 7 || (bits & (0b001001001 << n)) == (0b001001001 << n))
        || bits & 0b100010001 == 0b100010001
        || bits & 0b001010100 == 0b001010100
}
fn oracle(x: u16, o: u16, human: bool, cache: &mut HashMap<(u16, u16), i8>) -> i8 {
    // Position values distinguish faster wins and delayed forced losses.
    // Derive distance from the independent occupied bit mask, not game state.
    let played = (x | o).count_ones() as i8;
    if wins(x) {
        return -20 + played;
    }
    if wins(o) {
        return 20 - played;
    }
    if (x | o) == 0x1ff {
        return 0;
    }
    if let Some(&v) = cache.get(&(x, o)) {
        return v;
    }
    let moves = (0..9).map(|i| 1 << i).filter(|b| (x | o) & b == 0);
    let mut best = if human { i8::MAX } else { i8::MIN };
    for b in moves {
        if human {
            best = best.min(oracle(x | b, o, false, cache))
        } else {
            best = best.max(oracle(x, o | b, true, cache))
        }
    }
    cache.insert((x, o), best);
    best
}
#[test]
fn shipped_bot_chooses_an_optimal_move_on_every_reachable_nonterminal_o_position() {
    fn visit(
        x: u16,
        o: u16,
        human: bool,
        seen: &mut HashSet<(u16, u16)>,
        table: &mut HashMap<(u16, u16), i8>,
        checked: &mut usize,
    ) {
        if !seen.insert((x, o)) || wins(x) || wins(o) || (x | o) == 0x1ff {
            return;
        }
        if !human {
            let mut cells = std::array::from_fn(|i| {
                if x & (1 << i) != 0 {
                    Some(Mark::X)
                } else if o & (1 << i) != 0 {
                    Some(Mark::O)
                } else {
                    None
                }
            });
            let before = cells;
            for round in 0..8 {
                let chosen = reply(&mut cells, round).expect("a legal reply exists");
                assert_eq!(
                    before, cells,
                    "evaluation must leave the real board untouched"
                );
                let b = 1u16 << chosen;
                assert_eq!((x | o) & b, 0);
                let actual = oracle(x, o | b, true, table);
                let best = oracle(x, o, false, table);
                assert_eq!(
                    actual, best,
                    "wrong game-theoretic result at x={x:09b} o={o:09b} pick={chosen}"
                );
            }
            *checked += 1;
        }
        for b in (0..9).map(|i| 1u16 << i).filter(|b| (x | o) & b == 0) {
            if human {
                visit(x | b, o, false, seen, table, checked)
            } else {
                visit(x, o | b, true, seen, table, checked)
            }
        }
    }
    let (mut seen, mut table, mut checked) = (HashSet::new(), HashMap::new(), 0);
    visit(0, 0, true, &mut seen, &mut table, &mut checked);
    assert_eq!(seen.len(), 5478);
    assert_eq!(checked, 2097);
    println!("Independently confirmed outcome and optimal win/loss distance for all 8 replay preferences on {checked} nonterminal O-to-move boards among {} legal positions",seen.len());
}
