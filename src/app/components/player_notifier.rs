use std::cell::Cell;
use std::ops::Deref;
use std::rc::Rc;

use futures::channel::mpsc::UnboundedSender;
use gio::prelude::*;
use librespot::core::spotify_id::SpotifyId;
use librespot::core::SpotifyUri;

use crate::app::components::EventListener;
use crate::app::state::{
    Device, LoginAction, LoginEvent, LoginStartedEvent, PlaybackAction, PlaybackEvent,
    SettingsEvent,
};
use crate::app::{AppAction, AppEvent, AppModel, Dispatcher, SongsSource};
use crate::connect::{
    account_needs_official_client, remember_account_needs_official_client, ConnectCommand,
};
use crate::player::Command;

use canto_config::settings::SETTINGS;

enum CurrentlyPlaying {
    WithSource {
        source: SongsSource,
        offset: usize,
        song: String,
    },
    Songs {
        songs: Vec<String>,
        offset: usize,
    },
}

impl CurrentlyPlaying {
    fn song_id(&self) -> &String {
        match self {
            Self::WithSource { song, .. } => song,
            Self::Songs { songs, offset } => &songs[*offset],
        }
    }
}

pub struct PlayerNotifier {
    app_model: Rc<AppModel>,
    dispatcher: Dispatcher,
    command_sender: UnboundedSender<Command>,
    connect_command_sender: UnboundedSender<ConnectCommand>,
    // Kept alive so its `changed` signals keep firing for live DSP updates.
    _dsp_settings: gio::Settings,
    // Whether this account must play through the official client (PlayPlay DRM).
    use_official_client: bool,
    // A switch to the official client is in flight; avoid duplicate requests.
    official_client_pending: bool,
    // Where the next load starts (the last track, played again on reopening);
    // taken by the first load that goes out
    start_at: Cell<Option<u32>>,
}

impl PlayerNotifier {
    pub fn new(
        app_model: Rc<AppModel>,
        dispatcher: Dispatcher,
        command_sender: UnboundedSender<Command>,
        connect_command_sender: UnboundedSender<ConnectCommand>,
    ) -> Self {
        let dsp_settings = Self::watch_dsp_settings(command_sender.clone());
        Self::watch_skip_explicit_setting(&dsp_settings, &dispatcher);
        Self::watch_shuffle_separation_setting(&dsp_settings, &dispatcher);
        Self {
            app_model,
            dispatcher,
            command_sender,
            connect_command_sender,
            _dsp_settings: dsp_settings,
            use_official_client: account_needs_official_client(),
            official_client_pending: false,
            start_at: Cell::new(None),
        }
    }

    /// Watch the skip-explicit GSettings key (the preferences toggle) and
    /// dispatch a PlaybackAction whenever it changes, so the playback state
    /// stays in sync with the user's local preference.
    fn watch_skip_explicit_setting(settings: &gio::Settings, dispatcher: &Dispatcher) {
        let d = dispatcher.clone();
        settings.connect_changed(Some("skip-explicit"), move |settings, _| {
            let skip = settings.boolean("skip-explicit");
            d.dispatch(PlaybackAction::SetSkipExplicit(skip).into());
        });
    }

    fn watch_shuffle_separation_setting(settings: &gio::Settings, dispatcher: &Dispatcher) {
        let d = dispatcher.clone();
        settings.connect_changed(Some("shuffle-separation"), move |settings, _| {
            let separation = settings.uint("shuffle-separation");
            d.dispatch(PlaybackAction::SetShuffleSeparation(separation).into());
        });
    }

    /// Watch the equalizer, mono-audio, pan, and pitch GSettings keys and push
    /// changes to the local player immediately, so adjustments apply live with
    /// no player reload and no playback interruption.
    fn watch_dsp_settings(sender: UnboundedSender<Command>) -> gio::Settings {
        let settings = gio::Settings::new(SETTINGS);

        // Mono audio toggle.
        let s = sender.clone();
        settings.connect_changed(Some("mono-audio"), move |settings, _| {
            let enabled = settings.boolean("mono-audio");
            let _ = s.unbounded_send(Command::SetMono { enabled });
        });

        // Stereo pan / balance.
        let s = sender.clone();
        settings.connect_changed(Some("pan"), move |settings, _| {
            let pan = settings.double("pan");
            let _ = s.unbounded_send(Command::SetPan { pan });
        });

        // Pitch shift in cents.
        let s = sender.clone();
        settings.connect_changed(Some("pitch-cents"), move |settings, _| {
            let cents = settings.double("pitch-cents");
            let _ = s.unbounded_send(Command::SetPitch { cents });
        });

        // Crossfade duration in seconds.
        let s = sender.clone();
        settings.connect_changed(
            Some(canto_config::settings::CROSSFADE_SECONDS),
            move |settings, _| {
                let seconds = canto_config::settings::effective_crossfade_seconds(
                    settings.uint(canto_config::settings::CROSSFADE_SECONDS),
                );
                let _ = s.unbounded_send(Command::SetCrossfade { seconds });
            },
        );

        // 10-band EQ: any band change sends the full band array.
        for band_key in &[
            "eq-band-0",
            "eq-band-1",
            "eq-band-2",
            "eq-band-3",
            "eq-band-4",
            "eq-band-5",
            "eq-band-6",
            "eq-band-7",
            "eq-band-8",
            "eq-band-9",
        ] {
            let s = sender.clone();
            settings.connect_changed(Some(band_key), move |settings, _| {
                let bands = [
                    settings.double("eq-band-0"),
                    settings.double("eq-band-1"),
                    settings.double("eq-band-2"),
                    settings.double("eq-band-3"),
                    settings.double("eq-band-4"),
                    settings.double("eq-band-5"),
                    settings.double("eq-band-6"),
                    settings.double("eq-band-7"),
                    settings.double("eq-band-8"),
                    settings.double("eq-band-9"),
                ];
                let _ = s.unbounded_send(Command::SetEqualizer { bands });
            });
        }

        settings
    }

    fn is_playing(&self) -> bool {
        self.app_model.get_state().playback.is_playing()
    }

    fn currently_playing(&self) -> Option<CurrentlyPlaying> {
        let state = self.app_model.get_state();
        let song = state.playback.current_song_id()?;
        let source = state.playback.current_source().cloned();
        let context_offset = state.playback.current_context_index();
        let result = match (source, context_offset) {
            (Some(source), Some(offset)) if source.has_spotify_uri() => {
                CurrentlyPlaying::WithSource {
                    source,
                    offset,
                    song,
                }
            }
            _ => CurrentlyPlaying::Songs {
                songs: state.playback.upcoming_ids(),
                offset: 0,
            },
        };
        Some(result)
    }

    fn device(&self) -> impl Deref<Target = Device> + '_ {
        self.app_model.map_state(|s| s.playback.current_device())
    }

    fn notify_login(&self, event: &LoginEvent) {
        info!("notify_login: {:?}", event);
        match event {
            LoginEvent::LoginStarted(LoginStartedEvent::Restore) => {
                match self.app_model.api().provider_kind() {
                    canto_api::ProviderKind::Local => {
                        self.dispatcher.dispatch(
                            LoginAction::SetLoginSuccess("Local Library".to_string()).into(),
                        );
                    }
                    canto_api::ProviderKind::Subsonic => {
                        let (_, username, _) = canto_config::settings::subsonic_settings();
                        let label = if username.trim().is_empty() {
                            "Subsonic".to_string()
                        } else {
                            username
                        };
                        self.dispatcher
                            .dispatch(LoginAction::SetLoginSuccess(label).into());
                    }
                    canto_api::ProviderKind::Spotify | canto_api::ProviderKind::YouTubeMusic => {
                        self.send_command_to_local_player(Command::Restore);
                    }
                }
            }
            LoginEvent::LoginStarted(LoginStartedEvent::InitLogin) => {
                self.send_command_to_local_player(Command::InitLogin);
            }
            LoginEvent::LogoutCompleted => {
                self.send_command_to_local_player(Command::Logout);
            }
            _ => {}
        }
    }

    fn notify_connect_player(&self, event: &PlaybackEvent) {
        let event = event.clone();
        let currently_playing = self.currently_playing();
        let command = match event {
            PlaybackEvent::TrackChanged(_) | PlaybackEvent::SourceChanged => {
                match currently_playing {
                    Some(CurrentlyPlaying::WithSource {
                        source,
                        offset,
                        song,
                    }) => Some(ConnectCommand::PlayerLoadInContext {
                        source,
                        offset,
                        song,
                        position_ms: self.start_at.take(),
                    }),
                    Some(CurrentlyPlaying::Songs { songs, offset }) => {
                        Some(ConnectCommand::PlayerLoad {
                            songs,
                            offset,
                            position_ms: self.start_at.take(),
                        })
                    }
                    None => None,
                }
            }
            PlaybackEvent::TrackSeeked(position) => {
                Some(ConnectCommand::PlayerSeek(position as usize))
            }
            PlaybackEvent::PlaybackPaused => Some(ConnectCommand::PlayerPause),
            PlaybackEvent::RemoteSkip(true) => Some(ConnectCommand::PlayerNext),
            PlaybackEvent::RemoteSkip(false) => Some(ConnectCommand::PlayerPrevious),
            PlaybackEvent::PlaybackResumed => Some(ConnectCommand::PlayerResume),
            PlaybackEvent::VolumeSet(volume) => Some(ConnectCommand::PlayerSetVolume(
                (volume * 100f64).trunc() as u8,
            )),
            PlaybackEvent::RepeatModeChanged(mode) => Some(ConnectCommand::PlayerRepeat(mode)),
            PlaybackEvent::ShuffleChanged(shuffled) => {
                Some(ConnectCommand::PlayerShuffle(shuffled))
            }
            PlaybackEvent::TracksQueuedRemote(uris) => Some(ConnectCommand::AddToQueue(uris)),
            _ => None,
        };

        if let Some(command) = command {
            self.send_command_to_connect_player(command);
        }
    }

    fn request_official_client(&mut self) {
        if self.official_client_pending {
            return;
        }
        self.official_client_pending = true;
        self.send_command_to_local_player(Command::PlayerStop);
        self.send_command_to_connect_player(ConnectCommand::UseOfficialClient);
    }

    /// With the official-client mode on, "This Device" means "the Spotify app
    /// on this computer": starting playback locally hands off to it instead.
    fn route_local_event(&mut self, event: &PlaybackEvent) {
        if self.use_official_client {
            let wants_playback = match event {
                PlaybackEvent::TrackChanged(_) | PlaybackEvent::PlaybackResumed => true,
                PlaybackEvent::SourceChanged => self.is_playing(),
                _ => false,
            };
            if wants_playback {
                return self.request_official_client();
            }
        }
        self.notify_local_player(event);
    }

    fn notify_local_player(&self, event: &PlaybackEvent) {
        let is_spotify = self.app_model.api().provider_kind() == canto_api::ProviderKind::Spotify;
        let command = match event {
            PlaybackEvent::PlaybackPaused => Some(Command::PlayerPause),
            PlaybackEvent::PlaybackResumed => Some(Command::PlayerResume),
            PlaybackEvent::PlaybackStopped => Some(Command::PlayerStop),
            PlaybackEvent::VolumeSet(volume) => Some(Command::PlayerSetVolume(*volume)),
            PlaybackEvent::SkipExplicitChanged(skip) => {
                // Sync GSettings with the internal state so the UI toggle
                // reflects changes forced by the account's explicit filter.
                // GSettings deduplicates writes of the same value, so this
                // won't cause an infinite loop with the watcher.
                self._dsp_settings.set_boolean("skip-explicit", *skip).ok();
                None
            }
            PlaybackEvent::TrackChanged(id) => {
                info!("track changed: {}", id);
                if is_spotify {
                    SpotifyId::from_base62(id)
                        .ok()
                        .map(|track| Command::PlayerLoad {
                            track: SpotifyUri::Track { id: track },
                            resume: true,
                        })
                } else {
                    self.app_model
                        .api()
                        .stream_url(id)
                        .map(|url| Command::PlayerLoadStream { url, resume: true })
                }
            }
            PlaybackEvent::SourceChanged => {
                let resume = self.is_playing();
                if is_spotify {
                    self.currently_playing()
                        .and_then(|c| SpotifyId::from_base62(c.song_id()).ok())
                        .map(|track| Command::PlayerLoad {
                            track: SpotifyUri::Track { id: track },
                            resume,
                        })
                } else {
                    self.currently_playing()
                        .and_then(|c| self.app_model.api().stream_url(c.song_id()))
                        .map(|url| Command::PlayerLoadStream { url, resume })
                }
            }
            PlaybackEvent::TrackSeeked(position) => Some(Command::PlayerSeek(*position)),
            PlaybackEvent::Preload(id) if is_spotify => SpotifyId::from_base62(id)
                .ok()
                .map(|track| SpotifyUri::Track { id: track })
                .map(Command::PlayerPreload),
            _ => None,
        };

        let loads = matches!(command, Some(Command::PlayerLoad { .. }));
        if let Some(command) = command {
            self.send_command_to_local_player(command);
        }
        // Only a load takes it: on the official-client route the load comes
        // later, as a Connect command, after other events pass through here
        if let Some(position) = loads.then(|| self.start_at.take()).flatten() {
            self.send_command_to_local_player(Command::PlayerSeek(position));
        }
    }

    fn send_command_to_connect_player(&self, command: ConnectCommand) {
        self.connect_command_sender.unbounded_send(command).unwrap();
    }

    fn send_command_to_local_player(&self, command: Command) {
        let dispatcher = &self.dispatcher;
        self.command_sender
            .unbounded_send(command)
            .unwrap_or_else(|_| {
                dispatcher.dispatch(AppAction::LoginAction(LoginAction::SetLoginFailure));
            });
    }

    fn switch_device(&mut self, device: &Device) {
        // A switch that answers a press on play (the player here started
        // for it) must start the track, even if the app no longer counts
        // as playing by then
        let play_requested = std::mem::take(&mut self.official_client_pending);
        match device {
            Device::Connect(device) => {
                let was_playing = self.is_playing() || play_requested;
                self.send_command_to_local_player(Command::PlayerStop);
                self.send_command_to_connect_player(ConnectCommand::SetDevice(device.id.clone()));
                if was_playing {
                    self.notify_connect_player(&PlaybackEvent::SourceChanged);
                }
            }
            Device::Local => {
                self.send_command_to_connect_player(ConnectCommand::PlayerStop);
                self.route_local_event(&PlaybackEvent::SourceChanged);
            }
        }
    }
}

impl EventListener for PlayerNotifier {
    fn on_event(&mut self, event: &AppEvent) {
        let device = self.device().clone();
        match (device, event) {
            (_, AppEvent::LoginEvent(event)) => self.notify_login(event),
            (_, AppEvent::OfficialClientFailed) => {
                self.official_client_pending = false;
                self.start_at.set(None);
            }
            (_, AppEvent::PlaybackEvent(PlaybackEvent::ResumeFrom(position))) => {
                self.start_at.set(Some(*position));
            }
            (_, AppEvent::PlaybackEvent(PlaybackEvent::LastPlayedStaged)) => {
                self.send_command_to_connect_player(ConnectCommand::PrepareSoloist);
            }
            (_, AppEvent::OfficialClientRequested) => {
                // Librespot can't decrypt audio for this account: remember it
                // and hand playback to the official client from now on.
                if !self.use_official_client {
                    info!("account needs the official client; remembering it");
                    remember_account_needs_official_client();
                    self.use_official_client = true;
                }
                self.request_official_client();
            }
            (_, AppEvent::PlaybackEvent(PlaybackEvent::SwitchedDevice(d))) => {
                // Following another device (Alexa, phone) when Canto opens:
                // start Soloist in the background too, or this computer is
                // missing from the device list (it only lists running players)
                if let Device::Connect(connect) = d {
                    if self.use_official_client && !crate::connect::plays_here(&connect.label) {
                        self.send_command_to_connect_player(ConnectCommand::PrepareSoloist);
                    }
                }
                self.switch_device(d)
            }
            (Device::Local, AppEvent::PlaybackEvent(event)) => self.route_local_event(event),
            (Device::Local, AppEvent::SettingsEvent(SettingsEvent::PlayerSettingsChanged)) => {
                self.send_command_to_local_player(Command::ReloadSettings)
            }
            (Device::Connect(_), AppEvent::PlaybackEvent(event)) => {
                self.notify_connect_player(event)
            }
            _ => {}
        }
    }
}
