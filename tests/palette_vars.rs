use katakage::{
    css::Color,
    dom::Document,
    layout::{layout, Op, Scene},
};
use std::path::Path;
fn page(html: &str, w: i32) -> Scene {
    let d = Document::parse(html).unwrap();
    layout(&d, w, Path::new("."), Path::new("note.html"))
}
fn ink(s: &Scene, text: &str) -> Color {
    s.ops()
        .iter()
        .find_map(|op| match op {
            Op::Text { text: t, style, .. } if t == text => Some(style.color),
            _ => None,
        })
        .unwrap()
}
#[test]
fn theme_names_are_case_sensitive_and_aliases_inherit_their_computed_value() {
    let s = page(
        r#"<style>:root{--Ink:#152435;--ink:#345625;--Brand:var(--Ink);color:var(--Ink)}section{--Ink:#975432}.own{color:var(--Ink)}.fixed{color:var(--Brand)}.other{color:var(--ink)}.after{color:var(--Local);--Local:#192837}</style><section><p class=own>Own</p><p class=fixed>Fixed</p><p class=other>Other</p><p class=after>After</p></section>"#,
        390,
    );
    assert_eq!(ink(&s, "Own"), Color(0x97, 0x54, 0x32));
    assert_eq!(ink(&s, "Fixed"), Color(0x15, 0x24, 0x35));
    assert_eq!(ink(&s, "Other"), Color(0x34, 0x56, 0x25));
    assert_eq!(ink(&s, "After"), Color(0x19, 0x28, 0x37));
}
#[test]
fn missing_invalid_and_cyclic_winners_use_correct_fallbacks() {
    let s = page(
        r#"<style>body{color:#224466;--valid:#18ab42;--a:var(--b,red);--b:var(--a,blue);--self:var(--valid,var(--self));--number:16px}.one{color:var(--a,var(--unbound,rgb(68,85,102)))}.two{color:var(--self,#235742)}.three{color:red;color:var(--number)}.four{color:var(--valid,bogus)}.five{background:#ff00cc;background:var(--missing)}.six{--valid:initial;color:var(--valid,#314159)}.seven{--valid:inherit;color:var(--valid)}</style><p class=one>One</p><p class=two>Two</p><p class=three>Three</p><p class=four>Four</p><p class=five>Five</p><p class=six>Six</p><p class=seven>Seven</p>"#,
        420,
    );
    assert_eq!(ink(&s, "One"), Color(68, 85, 102));
    assert_eq!(ink(&s, "Two"), Color(0x23, 0x57, 0x42));
    assert_eq!(ink(&s, "Three"), Color(0x22, 0x44, 0x66));
    assert_eq!(ink(&s, "Four"), Color(0x18, 0xab, 0x42));
    assert_eq!(ink(&s, "Six"), Color(0x31, 0x41, 0x59));
    assert_eq!(ink(&s, "Seven"), Color(0x18, 0xab, 0x42));
    assert!(!s
        .ops()
        .iter()
        .any(|op| matches!(op, Op::Rect(_, Color(255, 0, 204)))));
}
#[test]
fn viewport_and_cascade_affect_palette_without_rewriting_chrome_or_other_documents() {
    let html = r#"<style>:root{--accent:#183a46;--page:#efe8d8}body{background:var(--page)}p{color:var(--accent)}p.named{--accent:#754c68!important}@media(max-width:480px){:root{--accent:#b13c65}}</style><p>Auto</p><p class=named style='--accent:#128571'>Named</p>"#;
    let a = page(html, 390);
    let b = page(html, 800);
    assert_eq!(ink(&a, "Auto"), Color(0xb1, 0x3c, 0x65));
    assert_eq!(ink(&b, "Auto"), Color(0x18, 0x3a, 0x46));
    assert_eq!(ink(&a, "Named"), Color(0x75, 0x4c, 0x68));
    assert_eq!(a.canvas, Some(Color(0xef, 0xe8, 0xd8)));
    let c = page("<p style='color:var(--accent, #327654)'>Fresh</p>", 500);
    assert_eq!(ink(&c, "Fresh"), Color(0x32, 0x76, 0x54));
}

#[test]
fn current_color_uses_the_final_element_ink_not_declaration_order() {
    let a=page("<style>:root{--Swatch:currentColor}body{background:var(--Swatch);color:#c73869}p{color:var(--Swatch)}</style><p>Paper</p>",390);
    assert_eq!(ink(&a, "Paper"), Color(0xc7, 0x38, 0x69));
    assert_eq!(a.canvas, Some(Color(0xc7, 0x38, 0x69)));
    let b = page(
        "<style>body{color:#448855;background:currentColor;background:#eeeeee}</style><p>Paper</p>",
        390,
    );
    assert_eq!(b.canvas, Some(Color(0xee, 0xee, 0xee)));
}
