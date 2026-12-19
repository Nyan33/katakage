//! One named local registration, one fresh native document window.
//! This is not a PWA runtime or an OS shortcut installer. No network or accounts.
use super::*;

impl App {
    fn persist_registrations(&mut self, before: Vec<model::InstalledApp>) -> Result<(), String> {
        if self.profile.is_none() {
            self.browser.apps = before;
            return Err("A writable local profile is required to save apps.".into());
        }
        self.notice.clear();
        self.save();
        if !self.notice.is_empty() {
            self.browser.apps = before;
            return Err(format!(
                "The saved app list was not changed. {}",
                self.notice
            ));
        }
        Ok(())
    }
    pub fn close_apps(&mut self) {
        for (_, w) in self.opened_apps.drain(..) {
            let _ = w.hide();
        }
    }
    pub fn app_command(&mut self, cmd: &str) -> Result<(), String> {
        if !LOCAL_APPS_AVAILABLE {
            return Err("Local apps are unavailable in this build.".into());
        }
        let ui = self.ui.upgrade().ok_or("Window closed.")?;
        if cmd == "app-close" {
            if self.standalone_name.is_some() {
                ui.hide().map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        if self.standalone_name.is_some() {
            return Err("Use the browser to manage apps.".into());
        }
        match cmd {
            "apps" => {
                self.panel = "apps".into();
            }
            "install-app" => {
                let view = self
                    .view
                    .as_ref()
                    .filter(|v| v.local_path().is_some())
                    .ok_or("Open a local document first.")?;
                let name: String = view
                    .page
                    .application_name()
                    .unwrap_or_else(|| docbadge::short(&view.page.title))
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(40)
                    .collect();
                ui.set_app_name(if name.trim().is_empty() {
                    "Local app".into()
                } else {
                    name.trim().into()
                });
                self.app_dedicated = true;
                self.panel = "install-app".into();
            }
            "app-identity:shared" | "app-identity:isolated" if self.panel == "install-app" => {
                self.app_dedicated = cmd.ends_with("isolated");
            }
            "confirm-app" if self.panel == "install-app" => {
                if self.view.is_none() {
                    return Err("The original page is no longer available.".into());
                }
                let before = self.browser.apps.clone();
                let id = self
                    .browser
                    .install_local_app(ui.get_app_name().as_str(), self.app_dedicated)?;
                self.persist_registrations(before)?;
                self.panel = format!("app-info:{id}");
            }
            _ => {
                let (action, id) = cmd.split_once(':').ok_or("Unknown app action.")?;
                let id = id.parse::<model::Id>().map_err(|_| "Unknown local app.")?;
                if !self.browser.apps.iter().any(|a| a.id == id) {
                    return Err("Unknown local app.".into());
                }
                if action == "app-info" {
                    self.panel = cmd.into();
                } else if self.panel != format!("app-info:{id}") {
                    return Err("Choose an app first.".into());
                } else if action == "remove-app" {
                    let before = self.browser.apps.clone();
                    self.browser.remove_local_app(id)?;
                    self.persist_registrations(before)?;
                    self.opened_apps.retain(|(which, w)| {
                        if *which == id {
                            let _ = w.hide();
                            false
                        } else {
                            true
                        }
                    });
                    self.panel = "apps".into();
                } else if action == "launch-app" {
                    self.launch_standalone(id)?;
                    self.panel.clear();
                } else {
                    return Err("Unknown app action.".into());
                }
            }
        }
        self.notice.clear();
        self.sync_views(false);
        Ok(())
    }
    fn launch_standalone(&mut self, id: model::Id) -> Result<(), String> {
        self.opened_apps.retain(|(_, w)| w.window().is_visible());
        // Revalidate the page and its scoped root, including reopening an existing window.
        let (reg, b, view) = self.browser.launch_local_app(id)?;
        if let Some((_, w)) = self.opened_apps.iter().find(|(k, _)| *k == id) {
            w.show().map_err(|e| e.to_string())?;
            w.invoke_focus_page();
            return Ok(());
        }
        if self.opened_apps.len() >= 8 {
            return Err("Close a local app window first.".into());
        }
        let ui = ShellWindow::new().map_err(|e| e.to_string())?;
        ui.set_standalone(true);
        let seed = view
            .local_path()
            .ok_or("The app has no local source.")?
            .to_owned();
        let mut child = App::from_browser(&ui, seed, b, Some(view))?;
        let icon = child.image_for(&reg.launch);
        ui.set_app_icon(if icon.size().width > 0 {
            icon
        } else {
            docbadge::native_icon(&reg.name, &reg.launch.address())
        });
        child.standalone_name = Some(reg.name);
        child.explicit_folder = true;
        let state = Rc::new(RefCell::new(child));
        wire(&ui, &state);
        state.borrow_mut().sync_views(true);
        ui.show().map_err(|e| e.to_string())?;
        ui.invoke_focus_page();
        self.opened_apps.push((id, ui));
        Ok(())
    }
}
