//! Preferences: the Integrations page (Genius, lyrics, scrobbling with
//! Last.fm and ListenBrainz).

use super::*;

impl SettingsDialog {
    pub(super) fn setup_integrations(&self) {
        let imp = self.imp();
        let settings = gio::Settings::new(SETTINGS);

        let weak_self = self.downgrade();
        imp.genius_guide_button.connect_clicked(move |_| {
            if let Some(dialog) = weak_self.upgrade() {
                present_genius_guide_dialog(&dialog);
            }
        });

        let weak_self = self.downgrade();
        imp.scrobbling_guide_button.connect_clicked(move |_| {
            if let Some(dialog) = weak_self.upgrade() {
                present_scrobbling_guide_dialog(&dialog);
            }
        });

        let weak_self = self.downgrade();
        let disconnect_settings = settings.clone();
        imp.lastfm_disconnect_btn.connect_clicked(move |_| {
            let _ = disconnect_settings.set_string(LASTFM_SESSION_KEY, "");
            let _ = disconnect_settings.set_string(LASTFM_USERNAME, "");
            let _ = disconnect_settings.set_boolean(LASTFM_SESSION_REJECTED, false);
            if let Some(dialog) = weak_self.upgrade() {
                *dialog.imp().lastfm_pending_token.borrow_mut() = None;
                dialog.refresh_lastfm_auth_row(&disconnect_settings);
            }
        });

        for key in [
            LASTFM_API_KEY,
            LASTFM_API_SECRET,
            LASTFM_SESSION_KEY,
            LASTFM_SESSION_REJECTED,
            LASTFM_USERNAME,
        ] {
            let weak_self = self.downgrade();
            let clear_pending = key == LASTFM_API_KEY || key == LASTFM_API_SECRET;
            settings.connect_changed(Some(key), move |s, _| {
                if let Some(dialog) = weak_self.upgrade() {
                    if clear_pending {
                        *dialog.imp().lastfm_pending_token.borrow_mut() = None;
                    }
                    dialog.refresh_lastfm_auth_row(s);
                }
            });
        }

        self.refresh_lastfm_auth_row(&settings);
    }

    pub(super) fn refresh_lastfm_auth_row(&self, settings: &gio::Settings) {
        let imp = self.imp();
        let api_key = settings.string(LASTFM_API_KEY);
        let api_secret = settings.string(LASTFM_API_SECRET);
        let session_key = settings.string(LASTFM_SESSION_KEY);
        let username = settings.string(LASTFM_USERNAME);
        let has_creds = !api_key.trim().is_empty() && !api_secret.trim().is_empty();
        let has_session = !session_key.trim().is_empty();
        let has_pending = imp.lastfm_pending_token.borrow().is_some();
        // Loving needs the account connected
        imp.lastfm_love_switch.set_visible(has_session);

        if has_session && settings.boolean(LASTFM_SESSION_REJECTED) {
            // Last.fm refused the saved connection: lead through connecting again
            imp.lastfm_auth_row.set_subtitle(&if has_pending {
                gettext("Step 1 opened in browser. Approve access, then click 2. Complete.")
            } else {
                gettext("Last.fm no longer accepts this connection. Your plays are kept: click 1. Open Auth to connect again")
            });
            imp.lastfm_step1_btn.set_sensitive(has_creds);
            imp.lastfm_step2_btn.set_sensitive(has_creds && has_pending);
            imp.lastfm_disconnect_btn.set_visible(true);
        } else if has_session {
            let status = if username.trim().is_empty() {
                gettext("Connected to Last.fm")
            } else {
                format!("{} {}", gettext("Connected as"), username.trim())
            };
            imp.lastfm_auth_row.set_subtitle(&status);
            imp.lastfm_step1_btn.set_sensitive(false);
            imp.lastfm_step2_btn.set_sensitive(false);
            imp.lastfm_disconnect_btn.set_visible(true);
        } else {
            imp.lastfm_disconnect_btn.set_visible(false);
            imp.lastfm_step1_btn.set_sensitive(has_creds);
            imp.lastfm_step2_btn.set_sensitive(has_creds && has_pending);
            let subtitle = if has_pending {
                gettext("Step 1 opened in browser. Approve access, then click 2. Complete.")
            } else if has_creds {
                gettext("Click 1. Open Auth to approve Canto in your browser")
            } else {
                gettext("Enter API Key and Secret above, then connect your account")
            };
            imp.lastfm_auth_row.set_subtitle(&subtitle);
        }
    }

    pub(super) fn connect_lastfm_auth(
        &self,
        client: canto_api::HttpClient,
        notify: Rc<dyn Fn(String)>,
    ) {
        let imp = self.imp();

        let weak_self = self.downgrade();
        let client_step1 = client.clone();
        let notify_step1 = Rc::clone(&notify);
        imp.lastfm_step1_btn.connect_clicked(move |btn| {
            let settings = gio::Settings::new(SETTINGS);
            let api_key = settings.string(LASTFM_API_KEY).trim().to_string();
            let api_secret = settings.string(LASTFM_API_SECRET).trim().to_string();
            if api_key.is_empty() || api_secret.is_empty() {
                notify_step1(gettext("Enter your Last.fm API Key and Secret first"));
                return;
            }

            btn.set_sensitive(false);
            let client = client_step1.clone();
            let weak_dialog = weak_self.clone();
            let notify_err = Rc::clone(&notify_step1);

            glib::spawn_future_local(async move {
                let res = LastFmClient::get_token(&client, &api_key, &api_secret).await;
                let Some(dialog) = weak_dialog.upgrade() else {
                    return;
                };
                match res {
                    Ok(token) => {
                        let url = build_auth_url(&api_key, &token);
                        *dialog.imp().lastfm_pending_token.borrow_mut() = Some(token);
                        open_external_url(&dialog, &url);
                        let s = gio::Settings::new(SETTINGS);
                        dialog.refresh_lastfm_auth_row(&s);
                    }
                    Err(_) => {
                        let s = gio::Settings::new(SETTINGS);
                        dialog.refresh_lastfm_auth_row(&s);
                        notify_err(gettext(
                            "Could not start Last.fm authorization. Check API credentials and network.",
                        ));
                    }
                }
            });
        });

        let weak_self = self.downgrade();
        imp.lastfm_step2_btn.connect_clicked(move |btn| {
            let Some(dialog) = weak_self.upgrade() else {
                return;
            };
            let Some(token) = dialog.imp().lastfm_pending_token.borrow().clone() else {
                notify(gettext("Run Step 1 first to open browser authorization"));
                return;
            };

            let settings = gio::Settings::new(SETTINGS);
            let api_key = settings.string(LASTFM_API_KEY).trim().to_string();
            let api_secret = settings.string(LASTFM_API_SECRET).trim().to_string();
            if api_key.is_empty() || api_secret.is_empty() {
                notify(gettext("Enter your Last.fm API Key and Secret first"));
                return;
            }

            btn.set_sensitive(false);
            let client = client.clone();
            let weak_dialog = weak_self.clone();
            let notify_cb = Rc::clone(&notify);

            glib::spawn_future_local(async move {
                let res = LastFmClient::get_session(&client, &api_key, &api_secret, &token).await;
                let Some(dialog) = weak_dialog.upgrade() else {
                    return;
                };
                let s = gio::Settings::new(SETTINGS);
                match res {
                    Ok(session) => {
                        let _ = s.set_string(LASTFM_SESSION_KEY, &session.key);
                        let _ = s.set_string(LASTFM_USERNAME, &session.username);
                        let _ = s.set_boolean(LASTFM_SESSION_REJECTED, false);
                        *dialog.imp().lastfm_pending_token.borrow_mut() = None;
                        dialog.refresh_lastfm_auth_row(&s);
                        let msg = if session.username.is_empty() {
                            gettext("Connected to Last.fm")
                        } else {
                            format!("{} {}", gettext("Connected to Last.fm as"), session.username)
                        };
                        notify_cb(msg);
                    }
                    Err(_) => {
                        dialog.refresh_lastfm_auth_row(&s);
                        notify_cb(gettext(
                            "Last.fm authorization is not approved yet. Approve in browser, then try Step 2 again.",
                        ));
                    }
                }
            });
        });
    }
}
