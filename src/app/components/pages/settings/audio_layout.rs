//! Preferences: the groups that come and go with Canto's own player (the
//! Audio page and the audio output and network groups of Advanced), and the
//! audio quality row.

use super::*;

impl SettingsDialog {
    pub(super) fn init_dynamic_audio_layout(&self) {
        let imp = self.imp();
        *imp.dynamic_audio.borrow_mut() = Some(imp::DynamicAudioLayout {
            audio_group: imp.audio_group.get(),
            audio_output_group: imp.audio_output_group.get(),
            normalisation_group: imp.normalisation_group.get(),
            equalizer: imp.equalizer.get(),
            pan: imp.pan.get(),
            pitch: imp.pitch.get(),
            network_group: imp.network_group.get(),
            soloist_group: imp.soloist_group.get(),
            caching_group: imp.caching_group.get(),
            visual_bridge_group: imp.visual_bridge_group.get(),
            audio_cache_size: imp.audio_cache_size.get(),
            clear_cache_row: imp.clear_cache_row.get(),
            local_attached: true,
            normalisation_attached: true,
            spotify_network_attached: true,
            soloist_attached: true,
            audio_cache_attached: true,
        });
    }

    pub(super) fn bind_backend_and_device(&self) {
        let widget = self.imp();

        let audio_backend = widget
            .audio_backend
            .downcast_ref::<libadwaita::ComboRow>()
            .unwrap();
        let alsa_device_row = widget
            .alsa_device_row
            .downcast_ref::<libadwaita::ActionRow>()
            .unwrap();
        // The ALSA device sits with the backend, in Advanced
        let audio_group = widget.audio_output_group.get();

        let row_for_backend = alsa_device_row.clone();
        let group_for_backend = audio_group.clone();
        audio_backend.connect_selected_notify(move |combo| {
            row_for_backend.set_visible(group_for_backend.get_visible() && combo.selected() == 1);
        });

        alsa_device_row.set_visible(audio_group.get_visible() && audio_backend.selected() == 1);
    }

    /// Installs a list factory on the Audio Quality combo row that renders the
    /// "Lossless" entry as a disabled option: its label is dimmed, it cannot be
    /// selected, and a warning icon is shown next to it. Hovering the warning
    /// icon reveals a tooltip explaining why the option is unavailable.
    pub(super) fn setup_bitrate_lossless_factory(&self) {
        // Index of the "Lossless" entry in the Audio Quality string list.
        const LOSSLESS_INDEX: u32 = 3;

        let player_bitrate = self
            .imp()
            .player_bitrate
            .downcast_ref::<libadwaita::ComboRow>()
            .unwrap();

        let factory = gtk::SignalListItemFactory::new();

        factory.connect_setup(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);

            let label = gtk::Label::new(None);
            label.set_xalign(0.0);
            label.set_hexpand(true);

            let warning = gtk::Image::from_icon_name("dialog-warning-symbolic");
            warning.set_visible(false);

            row.append(&label);
            row.append(&warning);
            item.set_child(Some(&row));
        });

        factory.connect_bind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let Some(row) = item.child().and_downcast::<gtk::Box>() else {
                return;
            };
            let Some(label) = row.first_child().and_downcast::<gtk::Label>() else {
                return;
            };
            let Some(warning) = row.last_child().and_downcast::<gtk::Image>() else {
                return;
            };

            let text = item
                .item()
                .and_downcast::<gtk::StringObject>()
                .map(|s| s.string().to_string())
                .unwrap_or_default();
            label.set_label(&text);

            if item.position() == LOSSLESS_INDEX {
                label.add_css_class("dim-label");
                warning.set_visible(true);
                row.set_tooltip_text(Some(&gettext("Unsupported due to legal restrictions.")));
                // Prevent the entry from being chosen from the dropdown.
                item.set_selectable(false);
                item.set_activatable(false);
            } else {
                // Reset state in case this list item widget is being reused.
                label.remove_css_class("dim-label");
                warning.set_visible(false);
                row.set_tooltip_text(None);
                item.set_selectable(true);
                item.set_activatable(true);
            }
        });

        // Only the popup list needs the custom factory; the selected value shown
        // on the row keeps the combo row's default rendering.
        player_bitrate.set_list_factory(Some(&factory));
    }

    /// Attaches or detaches the librespot-only audio/DSP/network groups and the
    /// audio-cache row according to `external_player` and `FeatureFlag::Normalisation`.
    ///
    /// Detaching from `PreferencesPage` / `PreferencesGroup` (rather than only
    /// calling `set_visible(false)`) is required so libadwaita's built-in
    /// Preferences search stops indexing inactive settings.
    pub(super) fn sync_audio_page_layout(&self) {
        let imp = self.imp();
        let gsettings = gio::Settings::new(SETTINGS);
        let is_spotify_source = gsettings.string(MUSIC_SOURCE) == "spotify";
        let show_local = !imp.external_player.get();
        let norm_enabled = gsettings.boolean(FeatureFlag::Normalisation.key());
        let show_norm = show_local && norm_enabled;
        let show_network = show_local && is_spotify_source;
        let show_cache = show_local && is_spotify_source;
        let show_soloist = is_spotify_source;

        let mut layout_guard = imp.dynamic_audio.borrow_mut();
        let Some(layout) = layout_guard.as_mut() else {
            return;
        };

        if layout.local_attached != show_local
            || layout.normalisation_attached != show_norm
            || layout.soloist_attached != show_soloist
        {
            let audio_page = imp.audio_page.get();
            if layout.local_attached {
                audio_page.remove(&layout.audio_group);
                audio_page.remove(&layout.equalizer);
                audio_page.remove(&layout.pan);
                audio_page.remove(&layout.pitch);
            }
            if layout.normalisation_attached {
                audio_page.remove(&layout.normalisation_group);
            }
            if layout.soloist_attached {
                audio_page.remove(&layout.soloist_group);
            }

            if show_local {
                audio_page.add(&layout.audio_group);
                if show_norm {
                    audio_page.add(&layout.normalisation_group);
                }
                audio_page.add(&layout.equalizer);
                audio_page.add(&layout.pan);
                audio_page.add(&layout.pitch);
            }
            if show_soloist {
                audio_page.add(&layout.soloist_group);
            }
        }

        // The Advanced page: audio output and network come and go with
        // Canto's own player; the page is put back in its order each time,
        // since a group added again goes to the end.
        if layout.local_attached != show_local || layout.spotify_network_attached != show_network {
            let advanced_page = imp.advanced_page.get();
            if layout.local_attached {
                advanced_page.remove(&layout.audio_output_group);
            }
            if layout.spotify_network_attached {
                advanced_page.remove(&layout.network_group);
            }
            advanced_page.remove(&layout.caching_group);
            advanced_page.remove(&layout.visual_bridge_group);

            if show_local {
                advanced_page.add(&layout.audio_output_group);
            }
            if show_network {
                advanced_page.add(&layout.network_group);
            }
            advanced_page.add(&layout.caching_group);
            advanced_page.add(&layout.visual_bridge_group);
        }

        layout.local_attached = show_local;
        layout.normalisation_attached = show_norm;
        layout.spotify_network_attached = show_network;
        layout.soloist_attached = show_soloist;

        if layout.audio_cache_attached != show_cache {
            let caching_group = imp.caching_group.get();
            if show_cache {
                caching_group.remove(&layout.clear_cache_row);
                caching_group.add(&layout.audio_cache_size);
                caching_group.add(&layout.clear_cache_row);
            } else {
                caching_group.remove(&layout.audio_cache_size);
            }
            layout.audio_cache_attached = show_cache;
        }
    }

    /// Hides the librespot-only audio, DSP, network, and audio-cache controls
    /// for accounts that must play through Soloist or the hidden Spotify app.
    pub(super) fn sync_external_player_visibility(&self) {
        self.sync_external_player_visibility_for(crate::connect::account_needs_official_client());
    }

    pub(super) fn sync_external_player_visibility_for(&self, external_player: bool) {
        self.imp().external_player.set(external_player);
        self.sync_audio_page_layout();
    }

    #[cfg(test)]
    pub(crate) fn set_external_player_for_tests(&self, external_player: bool) {
        self.sync_external_player_visibility_for(external_player);
    }
}
