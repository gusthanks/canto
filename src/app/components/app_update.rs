//! A newer Canto: the banner that says so, the update and the restart.
//!
//! Only inside a Flatpak, through Flatpak's own portal on the session bus
//! (`org.freedesktop.portal.Flatpak`). The portal looks for a newer version
//! by itself (every 30 minutes, never on a metered connection) and sends a
//! signal when there is one, so Canto keeps no timer and wakes for nothing.
//! It also installs the update, after asking the user once in a dialog of its
//! own, and starts the new version. It refuses an update that asks for more
//! permissions than the installed version has: that one goes through the
//! system's tools, and the banner says so.
//!
//! Outside a Flatpak (a package, a build from source) Canto cannot replace
//! itself and the package manager owns its updates: nothing is checked and
//! nothing is shown.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use gettextrs::gettext;
use gio::prelude::*;
use glib::variant::ToVariant;
use gtk::prelude::*;

use crate::app::components::EventListener;
use crate::app::state::UpdateStatus;
use crate::app::{AppAction, AppEvent, AppModel, Dispatcher};

const PORTAL_BUS: &str = "org.freedesktop.portal.Flatpak";
const PORTAL_PATH: &str = "/org/freedesktop/portal/Flatpak";
const PORTAL_INTERFACE: &str = "org.freedesktop.portal.Flatpak";
const MONITOR_INTERFACE: &str = "org.freedesktop.portal.Flatpak.UpdateMonitor";
const MONITOR_TOKEN: &str = "canto";
/// `FLATPAK_SPAWN_FLAGS_LATEST_VERSION`: start the installed version, not the
/// one that calls.
const SPAWN_LATEST_VERSION: u32 = 2;
/// Set on the Canto that the restart starts: it waits for the one that
/// started it to leave the session bus before it looks for a running Canto
/// (`wait_for_previous_canto` in `src/main.rs`).
pub const TAKEOVER_ENV: &str = "CANTO_TAKES_OVER";
const PORTAL_TIMEOUT_MS: i32 = 30_000;

fn in_flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}

/// What the three commits of an `UpdateAvailable` signal mean for the
/// running Canto.
fn status_of(running: &str, local: &str, remote: &str) -> UpdateStatus {
    if local != running {
        // Already installed (by the system's tools, or a moment ago by us):
        // a restart runs it, and finds anything newer on its own
        UpdateStatus::Installed
    } else if remote != local {
        UpdateStatus::Available
    } else {
        UpdateStatus::UpToDate
    }
}

/// The status in the `(a{sv})` of an `UpdateAvailable` signal. A commit the
/// portal left out counts as unchanged.
fn status_of_signal(parameters: &glib::Variant) -> Option<UpdateStatus> {
    if parameters.type_().as_str() != "(a{sv})" {
        return None;
    }
    let info = glib::VariantDict::new(Some(&parameters.child_value(0)));
    let running = info.lookup::<String>("running-commit").ok().flatten()?;
    let commit = |key: &str| {
        info.lookup::<String>(key)
            .ok()
            .flatten()
            .unwrap_or_else(|| running.clone())
    };
    let local = commit("local-commit");
    let remote = commit("remote-commit");
    Some(status_of(&running, &local, &remote))
}

#[derive(Debug, PartialEq, Eq)]
enum Progress {
    Running,
    /// Installed, or there was nothing left to install.
    Finished,
    Failed(String),
}

/// The state in the `(a{sv})` of a `Progress` signal: its `status` is 0 while
/// the update runs, 1 when there was nothing to install, 2 when it is done
/// and 3 when it failed.
fn progress_of_signal(parameters: &glib::Variant) -> Progress {
    if parameters.type_().as_str() != "(a{sv})" {
        return Progress::Running;
    }
    let info = glib::VariantDict::new(Some(&parameters.child_value(0)));
    match info.lookup::<u32>("status").ok().flatten() {
        Some(1) | Some(2) => Progress::Finished,
        Some(3) => {
            let text = |key: &str| {
                info.lookup::<String>(key)
                    .ok()
                    .flatten()
                    .unwrap_or_default()
            };
            Progress::Failed(format!("{} {}", text("error"), text("error_message")))
        }
        _ => Progress::Running,
    }
}

/// Where the portal puts the monitor of the connection `unique_name`
/// (":1.42"), so the signals can be subscribed to before it exists.
fn monitor_path(unique_name: &str, token: &str) -> String {
    let sender = unique_name.trim_start_matches(':').replace('.', "_");
    format!("{PORTAL_PATH}/update_monitor/{sender}/{token}")
}

/// A NUL-terminated byte string, as the portal's `ay` arguments want them.
fn bytestring(text: &str) -> Vec<u8> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    bytes
}

/// The standard streams, for the portal's `Spawn` to hand to what it starts:
/// the descriptors to send with the call, and the `a{uh}` that maps each
/// number in the new process to its place in that list. They have to be
/// given: the portal numbers its own descriptor for the environment right
/// after the highest one it is handed, and Flatpak refuses 0, 1 and 2 there
/// ("--env-fd: Cannot use reserved file descriptor"). A stream that is
/// closed here is /dev/null there.
fn standard_streams() -> (gio::UnixFDList, glib::Variant) {
    use std::os::fd::AsFd;

    let list = gio::UnixFDList::new();
    let streams = [
        std::io::stdin().as_fd().try_clone_to_owned(),
        std::io::stdout().as_fd().try_clone_to_owned(),
        std::io::stderr().as_fd().try_clone_to_owned(),
    ];
    let mut map = Vec::new();
    for (number, stream) in (0u32..).zip(streams) {
        let handle = match stream {
            Ok(stream) => list.append(stream),
            Err(_) => match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/null")
            {
                Ok(null) => list.append(null),
                Err(_) => continue,
            },
        };
        if let Ok(handle) = handle {
            map.push(glib::Variant::from_dict_entry(
                &number.to_variant(),
                &glib::variant::Handle(handle).to_variant(),
            ));
        }
    }
    let map = glib::Variant::array_from_iter_with_type(glib::VariantTy::new("{uh}").unwrap(), map);
    (list, map)
}

/// The arguments of the portal's `Spawn`: run `command` from the newest
/// installed version, with `TAKEOVER_ENV` set and the streams of
/// `standard_streams`.
fn spawn_parameters(command: &str, streams: glib::Variant) -> glib::Variant {
    let environment = glib::Variant::array_from_iter_with_type(
        glib::VariantTy::new("{ss}").unwrap(),
        [glib::Variant::from_dict_entry(
            &TAKEOVER_ENV.to_variant(),
            &"1".to_variant(),
        )],
    );
    glib::Variant::tuple_from_iter([
        bytestring("/").to_variant(),
        vec![bytestring(command)].to_variant(),
        streams,
        environment,
        SPAWN_LATEST_VERSION.to_variant(),
        glib::VariantDict::new(None).end(),
    ])
}

fn options(token: Option<&str>) -> glib::Variant {
    let options = glib::VariantDict::new(None);
    if let Some(token) = token {
        options.insert("handle_token", token);
    }
    glib::Variant::tuple_from_iter([options.end()])
}

/// What the banner shows for a status: its text, the label of its button if
/// it has one, and whether the update is running (a spinner, and no way to
/// dismiss it).
fn banner_content(status: UpdateStatus) -> Option<(String, Option<String>, bool)> {
    match status {
        UpdateStatus::UpToDate => None,
        UpdateStatus::Available => Some((
            // translators: Banner shown when a newer version of the app can be installed from inside the app (Flatpak only).
            gettext("A new version of Canto is available."),
            // translators: Button of the banner about a new version: it installs the update, then closes the app and opens the new version.
            Some(gettext("Update and Restart")),
            false,
        )),
        UpdateStatus::Installing => Some((
            // translators: Banner shown while the app installs its own update; the app restarts when it is done.
            gettext("Updating Canto…"),
            None,
            true,
        )),
        UpdateStatus::Installed => Some((
            // translators: Banner shown when a newer version of the app was installed (by the system) while this one is still running.
            gettext("A new version of Canto is installed. Restart to use it."),
            Some(gettext("Restart")),
            false,
        )),
        UpdateStatus::Failed => Some((
            // translators: Banner shown when the app could not install its own update. "flatpak update" is a command and stays as it is.
            gettext("Canto could not update itself. Update it with your app store, or run “flatpak update” in a terminal."),
            None,
            false,
        )),
    }
}

fn restart_by_hand_notice() -> String {
    // translators: Shown when the app was updated but could not restart by itself.
    gettext("Canto was updated. Close it and open it again to use the new version.")
}

/// The widgets of the banner under the top bar (`update_banner_revealer` in
/// `src/window.blp`).
#[derive(Clone)]
pub struct UpdateBanner {
    pub revealer: gtk::Revealer,
    pub label: gtk::Label,
    pub icon: gtk::Image,
    pub spinner: libadwaita::Spinner,
    pub action: gtk::Button,
    pub dismiss: gtk::Button,
}

impl UpdateBanner {
    pub fn from_builder(builder: &gtk::Builder) -> Self {
        Self {
            revealer: builder.object("update_banner_revealer").unwrap(),
            label: builder.object("update_banner_label").unwrap(),
            icon: builder.object("update_banner_icon").unwrap(),
            spinner: builder.object("update_banner_spinner").unwrap(),
            action: builder.object("update_banner_action").unwrap(),
            dismiss: builder.object("update_banner_dismiss").unwrap(),
        }
    }

    /// Dismissing hides the banner until the status changes again.
    fn connect_dismiss(&self) {
        let revealer = self.revealer.downgrade();
        self.dismiss.connect_clicked(move |_| {
            if let Some(revealer) = revealer.upgrade() {
                revealer.set_reveal_child(false);
            }
        });
    }

    pub fn show(&self, status: UpdateStatus) {
        let Some((text, button, running)) = banner_content(status) else {
            self.revealer.set_reveal_child(false);
            return;
        };
        self.label.set_label(&text);
        self.action.set_visible(button.is_some());
        if let Some(button) = button {
            self.action.set_label(&button);
        }
        self.icon.set_visible(!running);
        self.spinner.set_visible(running);
        self.dismiss.set_visible(!running);
        self.revealer.set_reveal_child(true);
    }
}

/// The open monitor: dropping it ends the two subscriptions.
struct Portal {
    connection: gio::DBusConnection,
    monitor: String,
    _signals: [gio::SignalSubscription; 2],
}

pub struct AppUpdate {
    banner: UpdateBanner,
    window: libadwaita::ApplicationWindow,
    app_model: Rc<AppModel>,
    dispatcher: Dispatcher,
    portal: Rc<RefCell<Option<Portal>>>,
    /// Whether the update that reports its progress is the one asked for
    /// here.
    installing: Rc<Cell<bool>>,
}

impl AppUpdate {
    pub fn new(
        banner: UpdateBanner,
        window: libadwaita::ApplicationWindow,
        app_model: Rc<AppModel>,
        dispatcher: Dispatcher,
    ) -> Self {
        banner.connect_dismiss();
        Self {
            banner,
            window,
            app_model,
            dispatcher,
            portal: Rc::new(RefCell::new(None)),
            installing: Rc::new(Cell::new(false)),
        }
    }

    /// Asks the portal for an update monitor and listens to it. Nothing
    /// happens when the portal is not there.
    fn watch(&self) {
        if !in_flatpak() || self.portal.borrow().is_some() {
            return;
        }
        let portal = Rc::clone(&self.portal);
        let dispatcher = self.dispatcher.clone();
        let installing = Rc::clone(&self.installing);
        let restart = self.restarter();
        glib::spawn_future_local(async move {
            let connection = match gio::bus_get_future(gio::BusType::Session).await {
                Ok(connection) => connection,
                Err(err) => {
                    info!("updates: no session bus: {err}");
                    return;
                }
            };
            let Some(unique_name) = connection.unique_name() else {
                return;
            };
            let monitor = monitor_path(&unique_name, MONITOR_TOKEN);

            // Before the monitor exists, so no signal is missed
            let on_available = connection.subscribe_to_signal(
                Some(PORTAL_BUS),
                Some(MONITOR_INTERFACE),
                Some("UpdateAvailable"),
                Some(&monitor),
                None,
                gio::DBusSignalFlags::NONE,
                {
                    let dispatcher = dispatcher.clone();
                    let installing = Rc::clone(&installing);
                    move |signal| {
                        let Some(status) = status_of_signal(signal.parameters) else {
                            return;
                        };
                        info!("updates: the portal reports {status:?}");
                        // While our own update runs its end decides
                        if !installing.get() {
                            dispatcher.dispatch(AppAction::SetUpdateStatus(status));
                        }
                    }
                },
            );
            let on_progress = connection.subscribe_to_signal(
                Some(PORTAL_BUS),
                Some(MONITOR_INTERFACE),
                Some("Progress"),
                Some(&monitor),
                None,
                gio::DBusSignalFlags::NONE,
                {
                    let dispatcher = dispatcher.clone();
                    move |signal| {
                        if !installing.get() {
                            return;
                        }
                        match progress_of_signal(signal.parameters) {
                            Progress::Running => {}
                            Progress::Finished => {
                                installing.set(false);
                                info!("updates: installed, restarting");
                                restart();
                            }
                            Progress::Failed(reason) => {
                                installing.set(false);
                                warn!("updates: the update failed: {reason}");
                                dispatcher
                                    .dispatch(AppAction::SetUpdateStatus(UpdateStatus::Failed));
                            }
                        }
                    }
                },
            );

            let reply = connection
                .call_future(
                    Some(PORTAL_BUS),
                    PORTAL_PATH,
                    PORTAL_INTERFACE,
                    "CreateUpdateMonitor",
                    Some(&options(Some(MONITOR_TOKEN))),
                    Some(glib::VariantTy::new("(o)").unwrap()),
                    gio::DBusCallFlags::NONE,
                    PORTAL_TIMEOUT_MS,
                )
                .await;
            match reply {
                Ok(reply) => {
                    let handle = reply.child_value(0).str().unwrap_or_default().to_string();
                    if handle != monitor {
                        // A portal that names its monitors another way would
                        // send its signals where nothing listens
                        warn!("updates: the monitor is at {handle}, not {monitor}: no notice");
                        return;
                    }
                    info!("updates: watching through the Flatpak portal");
                    portal.replace(Some(Portal {
                        connection,
                        monitor,
                        _signals: [on_available, on_progress],
                    }));
                }
                Err(err) => info!("updates: no update monitor: {err}"),
            }
        });
    }

    /// `app.update` is enabled only while it has something to do, so the
    /// banner's button, a shortcut or a call from outside cannot start an
    /// update twice.
    fn enable_action(&self, status: UpdateStatus) {
        let action = self
            .window
            .application()
            .and_then(|application| application.lookup_action("update"))
            .and_then(|action| action.downcast::<gio::SimpleAction>().ok());
        if let Some(action) = action {
            action.set_enabled(matches!(
                status,
                UpdateStatus::Available | UpdateStatus::Installed
            ));
        }
    }

    /// Installs the update. The portal asks the user in its own dialog the
    /// first time, then reports through `Progress` signals; the last one
    /// restarts Canto or shows the failure.
    fn install(&self) {
        let Some((connection, monitor)) = self
            .portal
            .borrow()
            .as_ref()
            .map(|portal| (portal.connection.clone(), portal.monitor.clone()))
        else {
            return;
        };
        if self.installing.replace(true) {
            return;
        }
        self.dispatcher
            .dispatch(AppAction::SetUpdateStatus(UpdateStatus::Installing));
        let dispatcher = self.dispatcher.clone();
        let installing = Rc::clone(&self.installing);
        glib::spawn_future_local(async move {
            let parameters = glib::Variant::tuple_from_iter([
                "".to_variant(),
                glib::VariantDict::new(None).end(),
            ]);
            let reply = connection
                .call_future(
                    Some(PORTAL_BUS),
                    &monitor,
                    MONITOR_INTERFACE,
                    "Update",
                    Some(&parameters),
                    None,
                    gio::DBusCallFlags::NONE,
                    PORTAL_TIMEOUT_MS,
                )
                .await;
            if let Err(err) = reply {
                warn!("updates: the portal refused the update: {err}");
                installing.set(false);
                dispatcher.dispatch(AppAction::SetUpdateStatus(UpdateStatus::Failed));
            }
        });
    }

    /// What restarts Canto into the installed version: the portal starts it,
    /// then this Canto keeps the open track and its spot and quits. The new
    /// one waits for this one to be gone (`TAKEOVER_ENV`).
    fn restarter(&self) -> impl Fn() + 'static {
        let window = self.window.downgrade();
        let app_model = Rc::clone(&self.app_model);
        let dispatcher = self.dispatcher.clone();
        move || {
            let window = window.clone();
            let app_model = Rc::clone(&app_model);
            let dispatcher = dispatcher.clone();
            glib::spawn_future_local(async move {
                let (streams, stream_map) = standard_streams();
                let started = match gio::bus_get_future(gio::BusType::Session).await {
                    Ok(connection) => connection
                        .call_with_unix_fd_list_future(
                            Some(PORTAL_BUS),
                            PORTAL_PATH,
                            PORTAL_INTERFACE,
                            "Spawn",
                            Some(&spawn_parameters("canto", stream_map)),
                            Some(glib::VariantTy::new("(u)").unwrap()),
                            gio::DBusCallFlags::NONE,
                            PORTAL_TIMEOUT_MS,
                            Some(&streams),
                        )
                        .await
                        .map(|_| ()),
                    Err(err) => Err(err),
                };
                if let Err(err) = started {
                    warn!("updates: could not start the new version: {err}");
                    dispatcher.dispatch(AppAction::SetUpdateStatus(UpdateStatus::UpToDate));
                    dispatcher.dispatch(AppAction::ShowNotification(restart_by_hand_notice()));
                    return;
                }
                crate::app::components::keep_last_played(&app_model);
                if let Some(application) = window.upgrade().and_then(|window| window.application())
                {
                    application.quit();
                }
            });
        }
    }
}

impl EventListener for AppUpdate {
    fn on_event(&mut self, event: &AppEvent) {
        match event {
            AppEvent::Started => self.watch(),
            AppEvent::UpdateStatusChanged(status) => {
                self.banner.show(*status);
                self.enable_action(*status);
            }
            AppEvent::UpdateInstallRequested(UpdateStatus::Available) => self.install(),
            AppEvent::UpdateInstallRequested(UpdateStatus::Installed) => (self.restarter())(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(entries: &[(&str, glib::Variant)]) -> glib::Variant {
        let info = glib::VariantDict::new(None);
        for (key, value) in entries {
            info.insert_value(key, value);
        }
        glib::Variant::tuple_from_iter([info.end()])
    }

    fn commits(running: &str, local: &str, remote: &str) -> glib::Variant {
        signal(&[
            ("running-commit", running.to_variant()),
            ("local-commit", local.to_variant()),
            ("remote-commit", remote.to_variant()),
        ])
    }

    #[test]
    fn the_commits_say_whether_to_update_or_only_to_restart() {
        assert_eq!(status_of("a", "a", "a"), UpdateStatus::UpToDate);
        assert_eq!(status_of("a", "a", "b"), UpdateStatus::Available);
        // Installed by the system while Canto runs
        assert_eq!(status_of("a", "b", "b"), UpdateStatus::Installed);
        // Installed, and something newer again: the restart comes first
        assert_eq!(status_of("a", "b", "c"), UpdateStatus::Installed);
    }

    #[test]
    fn an_update_signal_is_read_as_the_portal_sends_it() {
        assert_eq!(
            status_of_signal(&commits("a", "a", "b")),
            Some(UpdateStatus::Available)
        );
        assert_eq!(
            status_of_signal(&commits("a", "b", "b")),
            Some(UpdateStatus::Installed)
        );
        // Offline, the portal repeats the local commit as the remote one
        assert_eq!(
            status_of_signal(&commits("a", "a", "a")),
            Some(UpdateStatus::UpToDate)
        );
        // A commit left out counts as unchanged
        assert_eq!(
            status_of_signal(&signal(&[("running-commit", "a".to_variant())])),
            Some(UpdateStatus::UpToDate)
        );
        assert_eq!(status_of_signal(&signal(&[])), None);
        assert_eq!(status_of_signal(&"a".to_variant()), None);
    }

    #[test]
    fn a_progress_signal_ends_the_update_only_with_a_final_status() {
        let progress = |status: u32| signal(&[("status", status.to_variant())]);
        assert_eq!(progress_of_signal(&progress(0)), Progress::Running);
        assert_eq!(progress_of_signal(&progress(1)), Progress::Finished);
        assert_eq!(progress_of_signal(&progress(2)), Progress::Finished);
        assert_eq!(progress_of_signal(&signal(&[])), Progress::Running);
        let failed = signal(&[
            ("status", 3u32.to_variant()),
            (
                "error",
                "org.freedesktop.DBus.Error.NotSupported".to_variant(),
            ),
            ("error_message", "needs new permissions".to_variant()),
        ]);
        assert_eq!(
            progress_of_signal(&failed),
            Progress::Failed(
                "org.freedesktop.DBus.Error.NotSupported needs new permissions".to_string()
            )
        );
    }

    #[test]
    fn the_monitor_path_follows_the_portals_rule() {
        assert_eq!(
            monitor_path(":1.42", "canto"),
            "/org/freedesktop/portal/Flatpak/update_monitor/1_42/canto"
        );
    }

    #[test]
    fn the_portal_calls_have_the_types_the_portal_declares() {
        let (streams, stream_map) = standard_streams();
        let spawn = spawn_parameters("canto", stream_map);
        assert_eq!(spawn.type_().as_str(), "(ayaaya{uh}a{ss}ua{sv})");
        assert_eq!(spawn.child_value(0).get::<Vec<u8>>().unwrap(), b"/\0");
        assert_eq!(
            spawn.child_value(1).get::<Vec<Vec<u8>>>().unwrap(),
            [b"canto\0".to_vec()]
        );
        // Standard input, output and error, each at its own place in the
        // list that travels with the call: without them the portal's own
        // descriptor lands on 0 and Flatpak refuses to start anything
        let map = spawn.child_value(2);
        let numbers: Vec<u32> = (0..map.n_children())
            .map(|i| map.child_value(i).child_value(0).get::<u32>().unwrap())
            .collect();
        let handles: Vec<i32> = (0..map.n_children())
            .map(|i| {
                map.child_value(i)
                    .child_value(1)
                    .get::<glib::variant::Handle>()
                    .unwrap()
                    .0
            })
            .collect();
        assert_eq!(numbers, [0, 1, 2]);
        assert_eq!(handles, [0, 1, 2]);
        assert_eq!(streams.length(), 3);
        assert_eq!(
            spawn
                .child_value(3)
                .get::<std::collections::HashMap<String, String>>()
                .unwrap()
                .get(TAKEOVER_ENV)
                .map(String::as_str),
            Some("1")
        );
        assert_eq!(spawn.child_value(4).get::<u32>(), Some(2));
        assert_eq!(options(Some("canto")).type_().as_str(), "(a{sv})");
        assert_eq!(options(None).type_().as_str(), "(a{sv})");
    }

    #[test]
    fn every_status_but_up_to_date_has_a_banner() {
        assert!(banner_content(UpdateStatus::UpToDate).is_none());
        for (status, has_button, running) in [
            (UpdateStatus::Available, true, false),
            (UpdateStatus::Installing, false, true),
            (UpdateStatus::Installed, true, false),
            (UpdateStatus::Failed, false, false),
        ] {
            let (text, button, spins) = banner_content(status).unwrap();
            assert!(!text.is_empty());
            assert_eq!(button.is_some(), has_button, "{status:?}");
            assert_eq!(spins, running, "{status:?}");
        }
    }
}
