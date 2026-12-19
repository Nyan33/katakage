use katakage::view::View;
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
struct Lab(PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn editable_local_application_label_is_not_the_tab_title_or_navigation_target() {
    let lab = Lab(std::env::temp_dir().join(format!(
        "katakage-app-name-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )));
    fs::create_dir(&lab.0).unwrap();
    let a = lab.0.join("a.html");
    fs::write(&a,"<html><head><title>Document one</title><link rel='manifest' href='unread.webmanifest'><meta NAME='application-name' content='  '><meta name='Application-Name' content='  Rain  &amp; 図書館 '><meta name='application-name' content='Ignored duplicate'></head><body><a href='b.html'>Next</a></body></html>").unwrap();
    fs::write(lab.0.join("b.html"),"<title>Page two</title><body><meta name=application-name content='Outside the head'><p>Local</p>").unwrap();
    let mut view = View::open(&a).unwrap();
    assert_eq!(view.page.title, "Document one");
    assert_eq!(view.page.application_name(), Some("Rain & 図書館"));
    let scene = view.layout_viewport(480, 360);
    assert!(scene.find("Rain", 4).is_empty());
    assert_eq!(scene.keyboard_links().len(), 1);
    view.follow("b.html").unwrap();
    assert_eq!(view.page.application_name(), None);
    view.back().unwrap();
    assert_eq!(view.page.application_name(), Some("Rain & 図書館"));
    fs::write(
        a,
        "<title>Document one</title><meta name='application-name' content='Revised label'>",
    )
    .unwrap();
    view.reload().unwrap();
    assert_eq!(view.page.application_name(), Some("Revised label"));
}
