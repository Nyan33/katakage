//! Interactive, local checkbox/radio state. No text credentials, form query,
//! file picks, submission, web scripts or cross-document storage.
use crate::dom::{Document, Id, Node};
use std::collections::{BTreeMap, HashMap};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceKey {
    pub(crate) page: u64,
    pub(crate) node: Id,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceKind {
    Checkbox,
    Radio,
}
#[derive(Clone, Debug)]
pub struct ChoiceControl {
    pub key: ChoiceKey,
    pub kind: ChoiceKind,
    pub checked: bool,
    pub disabled: bool,
    pub rect: crate::layout::Rect,
    pub label: Option<String>,
}
impl ChoiceControl {
    /// DOM order of this control in its current document, including a disabled
    /// control. IDs are not global or persistent; activation requires the key.
    pub fn node_id(&self) -> Id {
        self.key.node
    }
}
#[derive(Clone, PartialEq, Eq, Hash)]
struct Group {
    form: Option<Id>,
    name: String,
}
pub(crate) struct Spec {
    pub kind: ChoiceKind,
    pub checked: bool,
    initial: bool,
    pub disabled: bool,
    group: Option<Group>,
}
pub(crate) struct Book {
    items: BTreeMap<Id, Spec>,
    pub(crate) labels: HashMap<Id, Id>,
}
fn kind(n: &Node) -> Option<ChoiceKind> {
    if n.tag() != "input" {
        return None;
    }
    let t = n.attr("type")?;
    if t.eq_ignore_ascii_case("checkbox") {
        Some(ChoiceKind::Checkbox)
    } else if t.eq_ignore_ascii_case("radio") {
        Some(ChoiceKind::Radio)
    } else {
        None
    }
}
fn disabled(doc: &Document, id: Id) -> bool {
    if doc.nodes[id].attr("disabled").is_some() {
        return true;
    }
    let mut child = id;
    while let Some(parent) = doc.nodes[child].parent {
        let n = &doc.nodes[parent];
        if n.tag() == "fieldset" && n.attr("disabled").is_some() {
            let first_legend = n
                .children
                .iter()
                .copied()
                .find(|&c| doc.nodes[c].tag() == "legend");
            if first_legend != Some(child) {
                return true;
            }
        }
        child = parent;
    }
    false
}
fn owner(doc: &Document, by_id: &HashMap<&str, Id>, id: Id) -> Option<Id> {
    if let Some(target) = doc.nodes[id].attr("form") {
        return by_id
            .get(target)
            .copied()
            .filter(|&p| doc.nodes[p].tag() == "form");
    }
    let mut child = id;
    while let Some(parent) = doc.nodes[child].parent {
        if doc.nodes[parent].tag() == "form" {
            return Some(parent);
        }
        child = parent;
    }
    None
}
fn first_choice_under(doc: &Document, items: &BTreeMap<Id, Spec>, label: Id) -> Option<Id> {
    let mut todo = vec![label];
    while let Some(id) = todo.pop() {
        if items.contains_key(&id) {
            return Some(id);
        }
        todo.extend(doc.nodes[id].children.iter().copied().rev());
    }
    None
}
impl Book {
    /// One sequential focus stop per *visible, enabled* named radio group. No
    /// strings or IDs are exposed by this private projection. When no member
    /// is selected, enter on the first or the last in traversal direction.
    pub(crate) fn radio_stops(
        &self,
        visible: &[ChoiceControl],
        page: u64,
        backward: bool,
    ) -> std::collections::HashSet<Id> {
        let mut groups = HashMap::<&Group, (Id, bool)>::new();
        for control in visible.iter().filter(|v| !v.disabled && v.key.page == page) {
            let id = control.node_id();
            let Some(spec) = self.items.get(&id) else {
                continue;
            };
            let Some(group) = spec.group.as_ref() else {
                continue;
            };
            let entry = groups.entry(group).or_insert((id, spec.checked));
            if spec.checked || (!entry.1 && if backward { id > entry.0 } else { id < entry.0 }) {
                *entry = (id, spec.checked);
            }
        }
        groups.into_values().map(|(id, _)| id).collect()
    }
    pub(crate) fn same_named_radio_group(&self, a: Id, b: Id) -> bool {
        self.items
            .get(&a)
            .and_then(|v| v.group.as_ref())
            .zip(self.items.get(&b).and_then(|v| v.group.as_ref()))
            .is_some_and(|(x, y)| x == y)
    }
    pub(crate) fn new(doc: &Document) -> Self {
        if !doc.nodes.iter().any(|n| kind(n).is_some()) {
            return Self {
                items: BTreeMap::new(),
                labels: HashMap::new(),
            };
        }
        let mut by_id = HashMap::new();
        for (i, n) in doc.nodes.iter().enumerate() {
            if let Some(key) = n.attr("id") {
                by_id.entry(key).or_insert(i);
            }
        }
        let mut items = BTreeMap::<Id, Spec>::new();
        let mut last = HashMap::<Group, Id>::new();
        for (id, n) in doc.nodes.iter().enumerate() {
            let Some(kind) = kind(n) else { continue };
            let checked = n.attr("checked").is_some();
            let group = if kind == ChoiceKind::Radio {
                n.attr("name").filter(|s| !s.is_empty()).map(|name| Group {
                    form: owner(doc, &by_id, id),
                    name: name.into(),
                })
            } else {
                None
            };
            if checked {
                if let Some(previous) = group.as_ref().and_then(|g| last.insert(g.clone(), id)) {
                    items.get_mut(&previous).expect("earlier radio").checked = false;
                }
            }
            items.insert(
                id,
                Spec {
                    kind,
                    checked,
                    initial: checked,
                    disabled: disabled(doc, id),
                    group,
                },
            );
        }
        for item in items.values_mut() {
            item.initial = item.checked;
        }
        let labels = doc
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.tag() == "label")
            .filter_map(|(id, n)| {
                let target = if let Some(key) = n.attr("for") {
                    by_id.get(key).copied().filter(|i| items.contains_key(i))
                } else {
                    first_choice_under(doc, &items, id)
                };
                target.map(|i| (id, i))
            })
            .collect();
        Self { items, labels }
    }
    pub(crate) fn get(&self, id: Id) -> Option<&Spec> {
        self.items.get(&id)
    }
    pub(crate) fn changes(&self) -> Vec<(Id, bool)> {
        self.items
            .iter()
            .filter(|(_, r)| r.initial != r.checked)
            .map(|(&id, r)| (id, r.checked))
            .collect()
    }
    pub(crate) fn restore(&mut self, values: &[(Id, bool)]) -> bool {
        if values.iter().any(|(id, _)| !self.items.contains_key(id)) {
            return false;
        }
        for r in self.items.values_mut() {
            r.checked = r.initial;
        }
        for &(id, on) in values {
            self.items.get_mut(&id).expect("checked node").checked = on;
        }
        true
    }
    pub(crate) fn toggle(&mut self, id: Id) -> Result<bool, String> {
        let target = self.items.get_mut(&id).ok_or("Unknown control")?;
        if target.disabled {
            return Err("Control is disabled".into());
        }
        if target.kind == ChoiceKind::Checkbox {
            target.checked = !target.checked;
            return Ok(target.checked);
        }
        if target.checked {
            return Ok(true);
        }
        target.checked = true;
        if let Some(group) = target.group.clone() {
            for (&other, state) in &mut self.items {
                if other != id && state.group.as_ref() == Some(&group) {
                    state.checked = false;
                }
            }
        }
        Ok(true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_named_radio_group_with_the_same_owner_changes() {
        let d=Document::parse("<form id='a'><input type='radio' name='x' checked id='one'><input type='radio' name='x' checked id='two'></form><form id='b'><input type='radio' name='x' checked id='independent'></form><input type='radio' name='x' form='a' id='remote'>").unwrap();
        let node = |key: &str| {
            d.nodes
                .iter()
                .position(|n| n.attr("id") == Some(key))
                .unwrap()
        };
        let mut b = Book::new(&d);
        assert!(b.same_named_radio_group(node("remote"), node("one")));
        assert!(!b.same_named_radio_group(node("remote"), node("independent")));
        assert!(!b.get(node("one")).unwrap().checked);
        assert!(b.get(node("two")).unwrap().checked);
        assert!(b.toggle(node("remote")).unwrap());
        assert!(!b.get(node("two")).unwrap().checked);
        assert!(b.get(node("independent")).unwrap().checked);
    }
    #[test]
    fn fieldset_disables_controls_except_for_its_first_legend() {
        let d=Document::parse("<fieldset disabled><legend><label><input id='first' type='checkbox'>First</label></legend><label for='second'>Second</label><input id='second' type='checkbox'></fieldset>").unwrap();
        let node = |key: &str| {
            d.nodes
                .iter()
                .position(|n| n.attr("id") == Some(key))
                .unwrap()
        };
        let mut b = Book::new(&d);
        assert_eq!(b.labels.len(), 2);
        assert!(b.toggle(node("first")).unwrap());
        assert!(b.toggle(node("second")).is_err());
    }
}
