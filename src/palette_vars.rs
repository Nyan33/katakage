//! Local, inherited CSS palette tokens. No I/O, URL resolution, or shell theme changes.
//! Supports whole-value `var()` and nested fallbacks for typed color properties only.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const NAMES: usize = 96;
const SIZE: usize = 2048;
const DEPTH: usize = 24;
type Map = BTreeMap<String, Arc<str>>;
#[derive(Clone, Debug, Default)]
pub(crate) struct Palette(Option<Arc<Map>>);
pub(crate) fn name(v: &str) -> bool {
    v.len() > 2
        && v.len() <= 96
        && v.starts_with("--")
        && v.as_bytes()[2..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
fn variable(v: &str) -> bool {
    v.as_bytes()
        .get(..4)
        .is_some_and(|s| s.eq_ignore_ascii_case(b"var("))
}
fn parts(v: &str) -> Option<(&str, Option<&str>)> {
    let body = v.get(4..)?.strip_suffix(')')?;
    // Custom names have no parentheses or commas. Everything after the first
    // comma belongs to the fallback, so e.g. rgba(10,20,30,0.5) stays intact.
    let (n, f) = body
        .split_once(',')
        .map_or((body, None), |(n, f)| (n, Some(f.trim())));
    let n = n.trim();
    name(n).then_some((n, f))
}
pub(crate) type Rank = (bool, bool, (u16, u16, u16), usize);
pub(crate) type Decls<'a> = BTreeMap<&'a str, (Rank, &'a str)>;
pub(crate) fn consider<'a>(local: &mut Decls<'a>, n: &'a str, v: &'a str, rank: Rank) {
    if v.len() > SIZE || !name(n) {
        return;
    }
    if local.get(n).is_some_and(|(r, _)| *r > rank)
        || (!local.contains_key(n) && local.len() >= NAMES)
    {
        return;
    }
    local.insert(n, (rank, v));
}
fn invalid_cycles<'a>(local: &Decls<'a>) -> BTreeSet<&'a str> {
    fn visit<'a>(
        n: &'a str,
        local: &Decls<'a>,
        done: &mut BTreeSet<&'a str>,
        stack: &mut Vec<&'a str>,
        bad: &mut BTreeSet<&'a str>,
    ) {
        if let Some(i) = stack.iter().position(|v| *v == n) {
            bad.extend(stack[i..].iter().copied());
            return;
        }
        if done.contains(n) {
            return;
        }
        let Some((_, mut value)) = local.get(n).copied() else {
            return;
        };
        if stack.len() >= DEPTH {
            bad.insert(n);
            return;
        }
        stack.push(n);
        // References inside a fallback also participate in a CSS dependency cycle.
        for _ in 0..DEPTH {
            if !variable(value) {
                break;
            }
            let Some((key, fallback)) = parts(value) else {
                break;
            };
            visit(key, local, done, stack, bad);
            if let Some(v) = fallback {
                value = v
            } else {
                break;
            }
        }
        stack.pop();
        done.insert(n);
    }
    let (mut done, mut stack, mut bad) = (BTreeSet::new(), vec![], BTreeSet::new());
    for &n in local.keys() {
        visit(n, local, &mut done, &mut stack, &mut bad);
    }
    bad
}
fn evaluate<'a>(
    mut text: &'a str,
    mut get: impl FnMut(&'a str) -> Option<Arc<str>>,
) -> Option<Arc<str>> {
    for _ in 0..DEPTH {
        if !variable(text) {
            return (!text.is_empty() && text.len() <= SIZE).then(|| Arc::from(text));
        }
        let (n, fallback) = parts(text)?;
        if let Some(value) = get(n) {
            return Some(value);
        }
        text = fallback?;
    }
    None
}
impl Palette {
    fn get(&self, n: &str) -> Option<Arc<str>> {
        self.0.as_ref()?.get(n).cloned()
    }
    pub(crate) fn resolve(&self, v: &str) -> Option<Arc<str>> {
        if !variable(v) {
            return None;
        }
        evaluate(v, |n| self.get(n))
    }
    pub(crate) fn is_ref(v: &str) -> bool {
        variable(v)
    }
    pub(crate) fn cascade<'a>(&self, local: &Decls<'a>) -> Self {
        if local.is_empty() {
            return self.clone();
        }
        let bad = invalid_cycles(local);
        fn compute<'a>(
            n: &'a str,
            local: &Decls<'a>,
            parent: &Palette,
            bad: &BTreeSet<&str>,
            memo: &mut BTreeMap<&'a str, Option<Arc<str>>>,
            depth: usize,
        ) -> Option<Arc<str>> {
            if depth >= DEPTH || bad.contains(n) {
                return None;
            }
            if let Some(v) = memo.get(n) {
                return v.clone();
            }
            let Some((_, raw)) = local.get(n).copied() else {
                return parent.get(n);
            };
            let result = if raw.eq_ignore_ascii_case("initial") {
                None
            } else if raw.eq_ignore_ascii_case("inherit") || raw.eq_ignore_ascii_case("unset") {
                parent.get(n)
            } else {
                evaluate(raw, |other| {
                    compute(other, local, parent, bad, memo, depth + 1)
                })
            };
            memo.insert(n, result.clone());
            result
        }
        let mut memo = BTreeMap::new();
        let mut map = self.0.as_deref().cloned().unwrap_or_default();
        for &n in local.keys() {
            let v = compute(n, local, self, &bad, &mut memo, 0);
            if let Some(v) = v {
                if map.len() < NAMES || map.contains_key(n) {
                    map.insert(n.to_owned(), v);
                }
            } else {
                map.remove(n);
            }
        }
        Self((!map.is_empty()).then(|| Arc::new(map)))
    }
}
