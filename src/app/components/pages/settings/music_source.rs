//! Preferences: the music source (Spotify, local folders, Subsonic) and its rows.

use super::*;

impl SettingsDialog {
    pub fn connect_music_source_changed<F>(&self, on_change: F)
    where
        F: Fn(&str) + 'static,
    {
        *self.imp().source_changed.0.borrow_mut() = Some(Box::new(on_change));
    }

    pub fn connect_local_folders_changed<F>(&self, on_change: F)
    where
        F: Fn(Vec<std::path::PathBuf>) + 'static,
    {
        *self.imp().folders_changed.0.borrow_mut() = Some(Box::new(on_change));
    }

    pub fn connect_rescan_local<F>(&self, on_rescan: F)
    where
        F: Fn() + 'static,
    {
        *self.imp().rescan_local.0.borrow_mut() = Some(Box::new(on_rescan));
    }

    pub(super) fn sync_music_source_rows(&self) {
        let imp = self.imp();
        let selected = imp.music_source_combo.selected();
        let is_local = selected == 1;
        let is_subsonic = selected == 2;
        imp.local_folders_row.set_visible(is_local);
        imp.settings_subsonic_url.set_visible(is_subsonic);
        imp.settings_subsonic_username.set_visible(is_subsonic);
        imp.settings_subsonic_password.set_visible(is_subsonic);
        imp.settings_subsonic_test_row.set_visible(is_subsonic);
        self.refresh_local_folders_subtitle();
    }

    pub(super) fn refresh_local_folders_subtitle(&self) {
        let folders = canto_config::settings::local_music_folders();
        let label = if folders.is_empty() {
            gettext("No folder selected")
        } else {
            folders
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        self.imp().local_folders_row.set_subtitle(&label);
    }

    pub(super) fn setup_music_source(&self) {
        let imp = self.imp();
        let settings = gio::Settings::new(SETTINGS);

        settings
            .bind(SUBSONIC_URL, &*imp.settings_subsonic_url, "text")
            .build();
        settings
            .bind(SUBSONIC_USERNAME, &*imp.settings_subsonic_username, "text")
            .build();
        settings
            .bind(SUBSONIC_PASSWORD, &*imp.settings_subsonic_password, "text")
            .build();

        // Every source but Spotify is experimental: say so where it is picked.
        // The names stay in the template; only the mark is added here.
        if let Some(sources) = imp
            .music_source_combo
            .model()
            .and_downcast::<gtk::StringList>()
        {
            // Translators: Shown in brackets after a music source in Preferences, as in "Local Files (Experimental)".
            let experimental = gettext("Experimental");
            for position in 1..sources.n_items() {
                if let Some(name) = sources.string(position) {
                    let marked = format!("{} ({})", name, experimental);
                    sources.splice(position, 1, &[marked.as_str()]);
                }
            }
        }

        imp.syncing_music_source.set(true);
        let idx = match settings.string(MUSIC_SOURCE).as_str() {
            "local" => 1,
            "subsonic" => 2,
            _ => 0,
        };
        imp.music_source_combo.set_selected(idx);
        imp.syncing_music_source.set(false);
        self.sync_music_source_rows();

        let weak_self = self.downgrade();
        let settings_combo = settings.clone();
        imp.music_source_combo
            .connect_selected_notify(move |combo| {
                let Some(dialog) = weak_self.upgrade() else {
                    return;
                };
                let source = match combo.selected() {
                    1 => "local",
                    2 => "subsonic",
                    _ => "spotify",
                };
                let _ = settings_combo.set_string(MUSIC_SOURCE, source);
                dialog.sync_music_source_rows();
                dialog.sync_audio_page_layout();
                if !dialog.imp().syncing_music_source.get() {
                    if let Some(cb) = dialog.imp().source_changed.0.borrow().as_ref() {
                        cb(source);
                    }
                }
            });

        let weak_self = self.downgrade();
        imp.add_local_folder_button.connect_clicked(move |btn| {
            let Some(dialog_self) = weak_self.upgrade() else {
                return;
            };
            let parent = btn.root().and_then(|r| r.downcast::<gtk::Window>().ok());
            let chooser = gtk::FileDialog::builder()
                .title(gettext("Choose Music Folder"))
                .modal(true)
                .build();
            let weak2 = dialog_self.downgrade();
            chooser.select_folder(parent.as_ref(), gio::Cancellable::NONE, move |res| {
                let Ok(folder) = res else {
                    return;
                };
                let Some(path) = folder.path() else {
                    return;
                };
                let folders = vec![path];
                canto_config::settings::set_local_music_folders(&folders);
                if let Some(d) = weak2.upgrade() {
                    d.refresh_local_folders_subtitle();
                    if let Some(cb) = d.imp().folders_changed.0.borrow().as_ref() {
                        cb(folders);
                    }
                }
            });
        });

        let weak_self = self.downgrade();
        imp.rescan_local_button.connect_clicked(move |_| {
            if let Some(d) = weak_self.upgrade() {
                if let Some(cb) = d.imp().rescan_local.0.borrow().as_ref() {
                    cb();
                }
            }
        });

        let weak_self = self.downgrade();
        imp.settings_subsonic_test_button
            .connect_clicked(move |btn| {
                let Some(d) = weak_self.upgrade() else {
                    return;
                };
                let (server_url, username, password) = canto_config::settings::subsonic_settings();
                let cfg = canto_api::SubsonicConfig {
                    server_url,
                    username,
                    password,
                };
                if !cfg.is_valid() {
                    d.imp()
                        .settings_subsonic_test_row
                        .set_subtitle(&gettext("Enter server URL, username, and password first"));
                    return;
                }
                btn.set_sensitive(false);
                d.imp()
                    .settings_subsonic_test_row
                    .set_subtitle(&gettext("Testing connection…"));
                let btn_clone = btn.clone();
                let weak2 = d.downgrade();
                glib::spawn_future_local(async move {
                    let res =
                        tokio::spawn(
                            async move { canto_api::test_subsonic_connection(&cfg).await },
                        )
                        .await;
                    btn_clone.set_sensitive(true);
                    let Some(d) = weak2.upgrade() else {
                        return;
                    };
                    let msg = match res {
                        Ok(Ok(ver)) => gettext("Connected ({})").replace("{}", &ver),
                        Ok(Err(e)) => format!("{e}"),
                        Err(e) => format!("{e}"),
                    };
                    d.imp().settings_subsonic_test_row.set_subtitle(&msg);
                });
            });
    }
}
