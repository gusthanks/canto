use canto_api::SubsonicConfig;
use canto_config::settings::subsonic_settings;
use gettextrs::gettext;
use gio::prelude::*;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::CompositeTemplate;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use url::Url;

use crate::app::components::EventListener;
use crate::app::state::{LoginEvent, LoginStartedEvent};
use crate::app::AppEvent;

use super::LoginModel;
mod imp {

    use libadwaita::subclass::prelude::AdwWindowImpl;

    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/io/github/gusthanks/Canto/components/login.ui")]
    pub struct LoginWindow {
        #[template_child]
        pub login_with_spotify_button: TemplateChild<gtk::Button>,

        #[template_child]
        pub use_local_folder_button: TemplateChild<gtk::Button>,

        #[template_child]
        pub connect_subsonic_toggle: TemplateChild<gtk::ToggleButton>,

        #[template_child]
        pub subsonic_revealer: TemplateChild<gtk::Revealer>,

        #[template_child]
        pub subsonic_url_entry: TemplateChild<libadwaita::EntryRow>,

        #[template_child]
        pub subsonic_user_entry: TemplateChild<libadwaita::EntryRow>,

        #[template_child]
        pub subsonic_pass_entry: TemplateChild<libadwaita::PasswordEntryRow>,

        #[template_child]
        pub subsonic_connect_button: TemplateChild<gtk::Button>,

        #[template_child]
        pub subsonic_status_label: TemplateChild<gtk::Label>,

        #[template_child]
        pub status_stack: TemplateChild<gtk::Stack>,

        #[template_child]
        pub custom_client_id_toggle: TemplateChild<gtk::ToggleButton>,

        #[template_child]
        pub custom_client_id_revealer: TemplateChild<gtk::Revealer>,

        #[template_child]
        pub custom_client_id_entry: TemplateChild<libadwaita::EntryRow>,

        #[template_child]
        pub copy_redirect_uri_button: TemplateChild<gtk::Button>,

        #[template_child]
        pub custom_client_id_hint: TemplateChild<gtk::Label>,

        #[template_child]
        pub browser_label: TemplateChild<gtk::Label>,

        #[template_child]
        pub copy_login_link_button: TemplateChild<gtk::Button>,

        #[template_child]
        pub retry_button: TemplateChild<gtk::Button>,

        pub syncing_client_id: Cell<bool>,

        /// The login page's address, once the login moved to the browser
        pub login_url: RefCell<Option<String>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LoginWindow {
        const NAME: &'static str = "LoginWindow";
        type Type = super::LoginWindow;
        type ParentType = libadwaita::Window;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for LoginWindow {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup_custom_client_id();
            self.obj().setup_copy_login_link();
        }
    }
    impl WidgetImpl for LoginWindow {}
    impl AdwWindowImpl for LoginWindow {}
    impl WindowImpl for LoginWindow {}
}

glib::wrapper! {
    pub struct LoginWindow(ObjectSubclass<imp::LoginWindow>) @extends gtk::Widget, gtk::Window, libadwaita::Window,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl Default for LoginWindow {
    fn default() -> Self {
        Self::new()
    }
}

impl LoginWindow {
    pub fn new() -> Self {
        glib::Object::new()
    }

    fn setup_custom_client_id(&self) {
        let imp = self.imp();
        let weak_self = self.downgrade();
        imp.custom_client_id_entry.connect_changed(move |entry| {
            let Some(window) = weak_self.upgrade() else {
                return;
            };
            if window.imp().syncing_client_id.get() || !entry.is_sensitive() {
                return;
            }
            canto_config::settings::set_spotify_client_id(entry.text().as_str());
        });

        imp.copy_redirect_uri_button.connect_clicked(|button| {
            button.clipboard().set_text(canto_auth::REDIRECT_URI);
            button.set_icon_name("object-select-symbolic");
            let weak_btn = button.downgrade();
            glib::timeout_add_local_once(Duration::from_millis(1500), move || {
                if let Some(btn) = weak_btn.upgrade() {
                    btn.set_icon_name("edit-copy-symbolic");
                }
            });
        });

        self.sync_custom_client_id();
    }

    fn setup_copy_login_link(&self) {
        let weak_self = self.downgrade();
        self.imp()
            .copy_login_link_button
            .connect_clicked(move |button| {
                let url = weak_self
                    .upgrade()
                    .and_then(|window| window.imp().login_url.borrow().clone());
                if let Some(url) = url {
                    button.clipboard().set_text(&url);
                    // translators: The "Copy Link" button of the login window, right after it copied the link.
                    button.set_label(&gettext("Link Copied"));
                }
            });
    }

    /// Says that the login goes on in the browser, or that no browser could
    /// be opened, and offers the login page's link to copy either way: a
    /// launcher that started is no proof that a browser opened.
    fn show_browser_status(&self, url: &str, opened: bool) {
        let imp = self.imp();
        imp.login_url.replace(Some(url.to_string()));
        let text = if opened {
            // translators: Shown on the login window after "Log in with Spotify…" opened the browser.
            gettext("Finish logging in in your browser. If it did not open, copy the link and open it yourself.")
        } else {
            // translators: Shown on the login window when "Log in with Spotify…" could not open a browser.
            gettext("Your browser could not be opened. Copy the link and open it yourself.")
        };
        imp.browser_label.set_label(&text);
        imp.copy_login_link_button.set_label(&gettext("Copy Link"));
        imp.copy_login_link_button.set_visible(true);
        imp.status_stack.set_visible_child_name("browser");
    }

    /// Answers the click at once. The login page's link takes a moment to
    /// come, and longer when the keyring is slow: until then a click must not
    /// look like nothing happened.
    fn show_login_starting(&self) {
        let imp = self.imp();
        imp.browser_label.set_label(&gettext("Connecting…"));
        imp.copy_login_link_button.set_visible(false);
        imp.status_stack.set_visible_child_name("browser");
    }

    #[cfg(test)]
    pub fn show_browser_status_for_tests(&self, url: &str, opened: bool) {
        self.show_browser_status(url, opened);
    }

    /// The status page shown, its text, and the copy button
    #[cfg(test)]
    pub fn browser_status_for_tests(&self) -> (String, String, gtk::Button) {
        let imp = self.imp();
        let page = imp
            .status_stack
            .visible_child_name()
            .map(|name| name.to_string())
            .unwrap_or_default();
        (
            page,
            imp.browser_label.label().to_string(),
            imp.copy_login_link_button.get(),
        )
    }

    /// Loads the persisted Client ID (or `CANTO_SPOTIFY_CLIENT_ID` override)
    /// into the discreet advanced section on the login window.
    pub fn sync_custom_client_id(&self) {
        let env_override = std::env::var(canto_auth::ENV_CLIENT_ID)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let saved = canto_config::settings::spotify_client_id();
        self.apply_custom_client_id_state(env_override.as_deref(), saved.as_deref());
    }

    fn apply_custom_client_id_state(&self, env_override: Option<&str>, saved: Option<&str>) {
        let imp = self.imp();
        imp.syncing_client_id.set(true);
        if let Some(env_id) = env_override {
            imp.custom_client_id_entry.set_text(env_id);
            imp.custom_client_id_entry.set_sensitive(false);
            // Translators: Shown on the login window when the CANTO_SPOTIFY_CLIENT_ID environment variable overrides the Client ID field.
            imp.custom_client_id_hint.set_label(&gettext(
                "Using CANTO_SPOTIFY_CLIENT_ID from the environment.",
            ));
            imp.custom_client_id_toggle.set_active(true);
        } else {
            let value = saved.unwrap_or("");
            imp.custom_client_id_entry.set_text(value);
            imp.custom_client_id_entry.set_sensitive(true);
            // Translators: Hint under the optional custom Spotify Client ID field on the login window.
            imp.custom_client_id_hint.set_label(&gettext(
                "Optional. Leave empty to use Canto’s built-in Client ID.",
            ));
            imp.custom_client_id_toggle.set_active(!value.is_empty());
        }
        imp.syncing_client_id.set(false);
    }

    #[cfg(test)]
    pub(crate) fn custom_client_id_parts_for_tests(
        &self,
    ) -> (
        gtk::ToggleButton,
        gtk::Revealer,
        libadwaita::EntryRow,
        gtk::Label,
    ) {
        let imp = self.imp();
        (
            imp.custom_client_id_toggle.get(),
            imp.custom_client_id_revealer.get(),
            imp.custom_client_id_entry.get(),
            imp.custom_client_id_hint.get(),
        )
    }

    #[cfg(test)]
    pub(crate) fn apply_custom_client_id_for_tests(
        &self,
        env_override: Option<&str>,
        saved: Option<&str>,
    ) {
        self.apply_custom_client_id_state(env_override, saved);
    }

    fn connect_close<F>(&self, on_close: F)
    where
        F: Fn() + 'static,
    {
        let window = self.upcast_ref::<libadwaita::Window>();
        window.connect_close_request(move |_| {
            on_close();
            glib::Propagation::Proceed
        });
    }

    fn connect_login_oauth_spotify<F>(&self, on_login_with_spotify_button: F)
    where
        F: Fn() + 'static,
    {
        let weak_win = self.downgrade();
        self.imp()
            .login_with_spotify_button
            .connect_clicked(move |_| {
                if let Some(win) = weak_win.upgrade() {
                    win.show_login_starting();
                }
                on_login_with_spotify_button();
            });
    }

    #[cfg(test)]
    pub fn connect_login_for_tests(&self, on_login: impl Fn() + 'static) -> gtk::Button {
        self.connect_login_oauth_spotify(on_login);
        self.imp().login_with_spotify_button.get()
    }

    fn connect_local_folder<F>(&self, on_choose: F)
    where
        F: Fn(Vec<PathBuf>) + 'static,
    {
        let weak_win = self.downgrade();
        let on_choose = Rc::new(on_choose);
        self.imp()
            .use_local_folder_button
            .connect_clicked(move |_| {
                let Some(win) = weak_win.upgrade() else {
                    return;
                };
                let dialog = gtk::FileDialog::builder()
                    .title(gettext("Choose Music Folder"))
                    .modal(true)
                    .build();
                let cb = Rc::clone(&on_choose);
                dialog.select_folder(Some(&win), gio::Cancellable::NONE, move |res| {
                    if let Ok(folder) = res {
                        if let Some(path) = folder.path() {
                            cb(vec![path]);
                        }
                    }
                });
            });
    }

    fn connect_subsonic<F>(&self, on_connect: F)
    where
        F: Fn(SubsonicConfig) + 'static,
    {
        let weak_win = self.downgrade();
        let on_connect = Rc::new(on_connect);
        self.imp()
            .subsonic_connect_button
            .connect_clicked(move |btn| {
                let Some(win) = weak_win.upgrade() else {
                    return;
                };
                let imp = win.imp();
                let cfg = SubsonicConfig {
                    server_url: imp.subsonic_url_entry.text().trim().to_string(),
                    username: imp.subsonic_user_entry.text().trim().to_string(),
                    password: imp.subsonic_pass_entry.text().to_string(),
                };
                if !cfg.is_valid() {
                    imp.subsonic_status_label
                        .set_label(&gettext("Enter URL, username, and password."));
                    return;
                }
                btn.set_sensitive(false);
                imp.subsonic_status_label.set_label(&gettext("Connecting…"));
                let weak_win2 = win.downgrade();
                let btn_clone = btn.clone();
                let cb = Rc::clone(&on_connect);
                glib::spawn_future_local(async move {
                    let test_cfg = cfg.clone();
                    let res = tokio::spawn(async move {
                        canto_api::test_subsonic_connection(&test_cfg).await
                    })
                    .await;
                    btn_clone.set_sensitive(true);
                    let Some(win) = weak_win2.upgrade() else {
                        return;
                    };
                    match res {
                        Ok(Ok(_ver)) => {
                            win.imp().subsonic_status_label.set_label("");
                            cb(cfg);
                        }
                        Ok(Err(e)) => {
                            win.imp().subsonic_status_label.set_label(&format!("{e}"));
                        }
                        Err(e) => {
                            win.imp().subsonic_status_label.set_label(&format!("{e}"));
                        }
                    }
                });
            });
    }

    fn sync_subsonic_fields(&self) {
        let (url, user, pass) = subsonic_settings();
        let imp = self.imp();
        if !url.is_empty() && imp.subsonic_url_entry.text().is_empty() {
            imp.subsonic_url_entry.set_text(&url);
        }
        if !user.is_empty() && imp.subsonic_user_entry.text().is_empty() {
            imp.subsonic_user_entry.set_text(&user);
        }
        if !pass.is_empty() && imp.subsonic_pass_entry.text().is_empty() {
            imp.subsonic_pass_entry.set_text(&pass);
        }
    }

    fn show_auth_error(&self, shown: bool) {
        let widget = self.imp();
        widget
            .status_stack
            .set_visible_child_name(if shown { "error" } else { "notice" });
    }

    /// Runs `on_retry` when "Try Again" is pressed. The button rests until
    /// the retry's outcome shows a status again.
    fn connect_retry<F>(&self, on_retry: F)
    where
        F: Fn() + 'static,
    {
        self.imp().retry_button.connect_clicked(move |button| {
            button.set_sensitive(false);
            on_retry();
        });
    }

    /// The saved login is fine, but Spotify could not be reached
    fn show_cannot_connect(&self) {
        let imp = self.imp();
        imp.retry_button.set_sensitive(true);
        imp.status_stack.set_visible_child_name("offline");
    }

    #[cfg(test)]
    pub fn show_cannot_connect_for_tests(&self) {
        self.show_cannot_connect();
    }

    #[cfg(test)]
    pub fn connect_retry_for_tests(&self, on_retry: impl Fn() + 'static) -> gtk::Button {
        self.connect_retry(on_retry);
        self.imp().retry_button.get()
    }

    fn show_login_error(&self) {
        self.imp()
            .status_stack
            .set_visible_child_name("login_error");
    }

    fn reset_status(&self) {
        self.imp().status_stack.set_visible_child_name("notice");
    }
}

pub struct Login {
    parent: gtk::Window,
    login_window: LoginWindow,
    model: Rc<LoginModel>,
    last_opened: RefCell<Option<(String, Instant)>>,
}

impl Login {
    pub fn new(parent: gtk::Window, model: LoginModel) -> Self {
        let model = Rc::new(model);

        let login_window = LoginWindow::new();

        login_window.connect_close(clone!(
            #[weak]
            parent,
            move || {
                if let Some(app) = parent.application() {
                    app.quit();
                }
            }
        ));

        login_window.connect_login_oauth_spotify(clone!(
            #[weak]
            model,
            move || {
                model.login_with_spotify();
            }
        ));

        login_window.connect_retry(clone!(
            #[weak]
            model,
            move || {
                model.try_autologin();
            }
        ));

        login_window.connect_local_folder(clone!(
            #[weak]
            model,
            move |folders| {
                model.login_with_local_folders(folders);
            }
        ));

        login_window.connect_subsonic(clone!(
            #[weak]
            model,
            move |cfg| {
                model.login_with_subsonic(cfg);
            }
        ));

        Self {
            parent,
            login_window,
            model,
            last_opened: RefCell::new(None),
        }
    }

    fn window(&self) -> &libadwaita::Window {
        self.login_window.upcast_ref::<libadwaita::Window>()
    }

    fn show_self(&self) {
        self.login_window.sync_custom_client_id();
        self.login_window.sync_subsonic_fields();
        self.window().set_transient_for(Some(&self.parent));
        self.window().set_modal(true);
        self.window().set_visible(true);
    }

    fn hide(&self) {
        self.login_window.reset_status();
        self.window().set_visible(false);
    }

    fn reveal_not_premium(&self) {
        self.show_self();
        self.login_window.show_auth_error(true);
    }

    fn reveal_error(&self) {
        self.show_self();
        self.login_window.show_login_error();
    }

    fn reveal_cannot_connect(&self) {
        self.show_self();
        self.login_window.show_cannot_connect();
    }

    /// Opens the login page and says so on the window, which until now gave
    /// no sign of it: with no browser to open, nothing happened on screen.
    fn open_login_url(&self, url: Url) {
        // Either way the window says where the login went, and offers the
        // link. It says so now: the browser is opened off the main loop, so
        // a launcher that never answers leaves this text and the link on
        // screen instead of a frozen window
        self.login_window.show_browser_status(url.as_str(), true);
        // Clicks made while the login was still starting arrive together,
        // each with the same page: one browser tab is enough for them
        let now = Instant::now();
        if opened_a_moment_ago(self.last_opened.borrow().as_ref(), url.as_str(), now) {
            return;
        }
        self.last_opened.replace(Some((url.to_string(), now)));
        let window = self.login_window.clone();
        let parent = self.window().clone();
        glib::spawn_future_local(async move {
            let opened = open_in_browser(
                url.as_str(),
                |target| open::that(&target).map_err(|e| e.to_string()),
                |target| async move {
                    gtk::UriLauncher::new(&target)
                        .launch_future(Some(&parent))
                        .await
                        .map_err(|e| e.to_string())
                },
                BROWSER_PATIENCE,
            )
            .await;
            if !opened {
                window.show_browser_status(url.as_str(), false);
            }
        });
    }
}

/// How long a launcher program, and then the desktop, get to take the login
/// page before the window stops counting on them.
const BROWSER_PATIENCE: Duration = Duration::from_secs(6);

/// A second click on purpose comes later than this; a burst of queued clicks
/// does not.
const SAME_PAGE_AGAIN_AFTER: Duration = Duration::from_secs(3);

fn opened_a_moment_ago(last: Option<&(String, Instant)>, url: &str, now: Instant) -> bool {
    last.is_some_and(|(last_url, at)| {
        last_url == url && now.saturating_duration_since(*at) < SAME_PAGE_AGAIN_AFTER
    })
}

/// Opens `url` in the browser and tells whether anything took it. `launcher`
/// is a program such as xdg-open: it runs on a worker thread, because it
/// blocks until that program exits, and inside a Flatpak that program waits
/// for the desktop's portal with no time limit. When it fails, or says
/// nothing for `patience`, `desktop` (GTK's own way, through the portal) gets
/// the same time. The main loop is never held.
async fn open_in_browser<L, D, F>(url: &str, launcher: L, desktop: D, patience: Duration) -> bool
where
    L: FnOnce(String) -> Result<(), String> + Send + 'static,
    D: FnOnce(String) -> F,
    F: std::future::Future<Output = Result<(), String>>,
{
    let target = url.to_string();
    match within(patience, gio::spawn_blocking(move || launcher(target))).await {
        Some(Ok(Ok(()))) => return true,
        Some(Ok(Err(e))) => warn!("no launcher program took the login page ({e})"),
        Some(Err(_)) => warn!("the launcher program for the login page panicked"),
        None => warn!("the launcher program did not answer in {patience:?}"),
    }
    match within(patience, desktop(url.to_string())).await {
        Some(Ok(())) => true,
        Some(Err(e)) => {
            warn!("the desktop could not open the login page: {e}");
            false
        }
        None => {
            warn!("the desktop did not answer in {patience:?} either");
            false
        }
    }
}

/// The result of `work`, or `None` when it takes longer than `patience`.
async fn within<T>(patience: Duration, work: impl std::future::Future<Output = T>) -> Option<T> {
    futures::pin_mut!(work);
    match futures::future::select(work, glib::timeout_future(patience)).await {
        futures::future::Either::Left((done, _)) => Some(done),
        futures::future::Either::Right(_) => None,
    }
}

#[cfg(test)]
mod browser_tests {
    use super::*;
    use std::time::Instant;

    fn run<T>(work: impl std::future::Future<Output = T>) -> T {
        glib::MainContext::new().block_on(work)
    }

    #[test]
    fn a_launcher_that_never_answers_does_not_hold_the_login() {
        let started = Instant::now();
        let asked_desktop = Rc::new(Cell::new(false));
        let asked = Rc::clone(&asked_desktop);
        let opened = run(open_in_browser(
            "https://example.org/login",
            |_| {
                // xdg-open waiting for a portal that does not reply
                std::thread::sleep(Duration::from_secs(4));
                Ok(())
            },
            move |_| {
                asked.set(true);
                async { Err("no portal".to_string()) }
            },
            Duration::from_millis(150),
        ));
        assert!(
            !opened,
            "nothing opened the page, so the window must say so"
        );
        assert!(
            asked_desktop.get(),
            "the desktop is asked when the launcher is silent"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "gave up on the silent launcher only after {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn the_desktop_is_asked_only_when_no_launcher_took_the_page() {
        let patience = Duration::from_secs(5);
        let asked = Rc::new(Cell::new(0));
        let count = Rc::clone(&asked);
        let opened = run(open_in_browser(
            "https://example.org/login",
            |_| Ok(()),
            move |_| {
                count.set(count.get() + 1);
                async { Ok(()) }
            },
            patience,
        ));
        assert!(opened);
        assert_eq!(asked.get(), 0, "a launcher that worked is enough");

        let count = Rc::clone(&asked);
        let opened = run(open_in_browser(
            "https://example.org/login",
            |_| Err("xdg-open: not found".to_string()),
            move |target| {
                count.set(count.get() + 1);
                async move {
                    assert_eq!(target, "https://example.org/login");
                    Ok(())
                }
            },
            patience,
        ));
        assert!(opened, "the desktop took it");
        assert_eq!(asked.get(), 1);

        // A desktop that never answers either: the window says it could not open
        let opened = run(open_in_browser(
            "https://example.org/login",
            |_| Err("xdg-open: not found".to_string()),
            |_| futures::future::pending::<Result<(), String>>(),
            Duration::from_millis(150),
        ));
        assert!(!opened);
    }

    #[test]
    fn a_burst_of_queued_clicks_opens_the_page_once() {
        let start = Instant::now();
        let page = "https://accounts.example.invalid/authorize";
        let last = (page.to_string(), start);

        assert!(!opened_a_moment_ago(None, page, start));
        assert!(opened_a_moment_ago(
            Some(&last),
            page,
            start + Duration::from_millis(40)
        ));
        assert!(
            !opened_a_moment_ago(Some(&last), page, start + Duration::from_secs(5)),
            "a click made on purpose later opens the page again"
        );
        assert!(!opened_a_moment_ago(
            Some(&last),
            "https://accounts.example.invalid/other",
            start + Duration::from_millis(40)
        ));
    }
}

impl EventListener for Login {
    fn on_event(&mut self, event: &AppEvent) {
        match event {
            AppEvent::LoginEvent(LoginEvent::LoginCompleted) => {
                self.hide();
            }
            AppEvent::LoginEvent(LoginEvent::NotPremium) => {
                self.reveal_not_premium();
            }
            AppEvent::LoginEvent(LoginEvent::LoginFailed) => {
                self.reveal_error();
            }
            AppEvent::LoginEvent(LoginEvent::CannotConnect) => {
                self.reveal_cannot_connect();
            }
            AppEvent::LoginEvent(LoginEvent::LoginStarted(LoginStartedEvent::OpenUrl(url))) => {
                self.open_login_url(url.clone());
            }
            AppEvent::Started => {
                self.model.try_autologin();
            }
            AppEvent::LoginEvent(LoginEvent::LogoutCompleted) => {
                self.show_self();
            }
            _ => {}
        }
    }
}
