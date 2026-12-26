use gettextrs::gettext;
use std::borrow::Cow;

use crate::app::components::labels;
use crate::app::models::{ImageSet, Playlist, PlaylistSummary, Track};
use crate::app::state::{
    browser_state::{BrowserAction, BrowserEvent, BrowserState},
    login_state::{LoginAction, LoginEvent, LoginState},
    playback_state::{Device, PlaybackAction, PlaybackEvent, PlaybackState},
    screen_states::liked_statuses,
    selection_state::{SelectionAction, SelectionContext, SelectionEvent, SelectionState},
    settings_state::{SettingsAction, SettingsEvent, SettingsState},
    EntryKey, Route, SpotifyLink, UpdatableState,
};

/// What the "Undo" button of a notice puts back (`AppAction::ShowUndo`,
/// run by `run_undo` in `components/mod.rs`).
#[derive(Clone, Debug)]
pub enum Undo {
    /// Like these tracks again.
    SaveTracks(Vec<Track>),
    /// Add these tracks to the playlist again. They go to its end: the
    /// places they had are not kept.
    AddTracksToPlaylist(String, Vec<Track>),
}

/// Where a newer Canto stands, as the Flatpak portal reports it
/// (`src/app/components/app_update.rs`). Outside a Flatpak it never leaves
/// `UpToDate`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    UpToDate,
    /// A newer version can be downloaded and installed.
    Available,
    /// The update is being installed, on the user's request.
    Installing,
    /// A newer version is installed (by Canto or by the system's own tools)
    /// while this one still runs: a restart away.
    Installed,
    /// The update could not be installed from inside the app.
    Failed,
}

// It's a big one...
// All possible actions!
// It's probably a VERY poor way to layout such a big enum, just look at the size, I'm so sorry I am not a sytems programmer
// Could use a few more Boxes maybe?
#[derive(Clone, Debug)]
pub enum AppAction {
    // With sub categories :)
    PlaybackAction(PlaybackAction),
    BrowserAction(BrowserAction),
    SelectionAction(SelectionAction),
    LoginAction(LoginAction),
    SettingsAction(SettingsAction),
    Start,
    Raise,
    ShowNotification(String),
    // A notice with an "Undo" button, for something just removed
    ShowUndo(String, Undo),
    // A Spotify link from outside Canto (a `spotify:` URI handed to the app,
    // or MPRIS OpenUri): albums, artists and playlists open their page; a
    // song opens its album (resolved by ClipboardImport, which has the API)
    OpenLink(String),
    // Like or unlike the playing track from outside Canto (D-Bus
    // io.github.gusthanks.Canto.Player.ToggleLiked, used by bar widgets)
    ToggleCurrentTrackLike,
    ShowRestartRequired,
    // Account can't be decrypted by librespot (PlayPlay DRM): play through
    // the official Spotify client over Connect instead.
    UseOfficialClient,
    OfficialClientFailed,
    SetConnectionLost(bool),
    // A newer Canto was found, is being installed, was installed or failed
    SetUpdateStatus(UpdateStatus),
    // The update banner's button, or the `app.update` action: install the
    // update and restart, or only restart when it is already installed
    InstallUpdate,
    NotifyLyricsUpdated(String),
    // Cross-state actions
    QueueSelection,
    QueueTracks { tracks: Vec<Track> },
    DequeueSelection,
    SaveSelection,
    UnsaveSelection,
    EnableSelection(SelectionContext),
    CancelSelection,
    CreatePlaylist(Playlist),
    UpdatePlaylistName(PlaylistSummary),
    UpdatePlaylistArt(String, ImageSet),
    RemovePlaylist(String),
}

// Not actual actions, just neat wrappers
impl AppAction {
    #[allow(non_snake_case)]
    pub fn ViewAlbum(id: String) -> Self {
        BrowserAction::Navigate(Route::Album(id)).into()
    }

    #[allow(non_snake_case)]
    pub fn ViewArtist(id: String) -> Self {
        BrowserAction::Navigate(Route::Artist(id)).into()
    }

    #[allow(non_snake_case)]
    pub fn ViewPlaylist(id: String) -> Self {
        BrowserAction::Navigate(Route::Playlist(id)).into()
    }

    #[allow(non_snake_case)]
    pub fn ViewUser(id: String) -> Self {
        BrowserAction::Navigate(Route::User(id)).into()
    }

    #[allow(non_snake_case)]
    pub fn ViewSearch() -> Self {
        BrowserAction::Navigate(Route::Search).into()
    }
}

// Actions mutate stuff, and we know what changed thanks to these events
#[derive(Clone, Debug)]
pub enum AppEvent {
    // Also subcategorized
    PlaybackEvent(PlaybackEvent),
    BrowserEvent(BrowserEvent),
    SelectionEvent(SelectionEvent),
    LoginEvent(LoginEvent),
    Started,
    Raised,
    NotificationShown(String),
    UndoShown(String, Undo),
    LinkOpenRequested(SpotifyLink),
    CurrentTrackLikeToggleRequested,
    RestartRequiredShown,
    OfficialClientRequested,
    OfficialClientFailed,
    ConnectionLostChanged(bool),
    UpdateStatusChanged(UpdateStatus),
    UpdateInstallRequested(UpdateStatus),
    LyricsUpdated(String),
    SettingsEvent(SettingsEvent),
}

// The actual state, split five-ways
pub struct AppState {
    started: bool,
    // Whether the app has lost its connection to Spotify. Driven by the
    // player's session-health path; kept here as a single source of truth so
    // the transient banner event is only emitted on an actual change.
    connection_lost: bool,
    update: UpdateStatus,
    pub playback: PlaybackState,
    pub browser: BrowserState,
    pub selection: SelectionState,
    pub logged_user: LoginState,
    pub settings: SettingsState,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            started: false,
            connection_lost: false,
            update: UpdateStatus::UpToDate,
            playback: Default::default(),
            browser: BrowserState::new(),
            selection: Default::default(),
            logged_user: Default::default(),
            settings: Default::default(),
        }
    }

    pub fn update_state(&mut self, message: AppAction) -> Vec<AppEvent> {
        match message {
            AppAction::Start if !self.started => {
                self.started = true;
                vec![AppEvent::Started]
            }
            // Couple of actions that don't mutate the state (not intested in keeping track of what they change)
            // they're here just to have a consistent way of doing things (always an Action)
            AppAction::ShowNotification(c) => vec![AppEvent::NotificationShown(c)],
            AppAction::ShowUndo(text, undo) => vec![AppEvent::UndoShown(text, undo)],
            AppAction::ToggleCurrentTrackLike => vec![AppEvent::CurrentTrackLikeToggleRequested],
            AppAction::OpenLink(text) => match SpotifyLink::parse(&text) {
                Some(link) => vec![AppEvent::LinkOpenRequested(link)],
                None => vec![AppEvent::NotificationShown(gettext("Failed to open link!"))],
            },
            AppAction::ShowRestartRequired => vec![AppEvent::RestartRequiredShown],
            AppAction::UseOfficialClient => vec![AppEvent::OfficialClientRequested],
            AppAction::OfficialClientFailed => vec![AppEvent::OfficialClientFailed],
            AppAction::SetConnectionLost(lost) => {
                // Real state, deduplicated: only emit the event (and move the
                // banner) when the connection status actually changes, so
                // repeated raise/clear calls from the reconnect path are no-ops.
                if self.connection_lost == lost {
                    vec![]
                } else {
                    self.connection_lost = lost;
                    vec![AppEvent::ConnectionLostChanged(lost)]
                }
            }
            AppAction::SetUpdateStatus(status) => {
                if self.update == status {
                    vec![]
                } else {
                    self.update = status;
                    vec![AppEvent::UpdateStatusChanged(status)]
                }
            }
            // Only when there is something to install or to restart into: the
            // action can also arrive from outside (D-Bus) at any time
            AppAction::InstallUpdate => match self.update {
                UpdateStatus::Available | UpdateStatus::Installed => {
                    vec![AppEvent::UpdateInstallRequested(self.update)]
                }
                _ => vec![],
            },
            AppAction::Raise => vec![AppEvent::Raised],
            AppAction::NotifyLyricsUpdated(track_id) => vec![AppEvent::LyricsUpdated(track_id)],
            // Cross-state actions: multiple "substates" are affected by these actions, that's why they're handled here
            // Might need some clean-up
            AppAction::QueueSelection => {
                let tracks = self.selection.take_selection();
                let mut events = self.queue_tracks(tracks);
                events.push(SelectionEvent::SelectionModeChanged(false).into());
                events
            }
            AppAction::QueueTracks { tracks } => self.queue_tracks(tracks),
            AppAction::DequeueSelection => {
                let keys: Vec<EntryKey> = self
                    .selection
                    .take_keyed_selection()
                    .iter()
                    .filter_map(|(key, _)| key.parse().ok())
                    .collect();
                self.playback.dequeue(&keys);

                vec![
                    SelectionEvent::SelectionModeChanged(false).into(),
                    PlaybackEvent::PlaylistChanged.into(),
                ]
            }
            AppAction::SaveSelection => {
                let tracks = self.selection.take_selection();
                let mut events: Vec<AppEvent> = forward_action(
                    BrowserAction::SaveTracks(tracks),
                    self.browser.home_state_mut().unwrap(),
                );
                events.push(SelectionEvent::SelectionModeChanged(false).into());
                events
            }
            AppAction::UnsaveSelection => {
                let tracks: Vec<String> = self
                    .selection
                    .take_selection()
                    .into_iter()
                    .map(|s| s.rri.id)
                    .collect();
                let mut events: Vec<AppEvent> = forward_action(
                    BrowserAction::RemoveSavedTracks(tracks),
                    self.browser.home_state_mut().unwrap(),
                );
                events.push(SelectionEvent::SelectionModeChanged(false).into());
                events
            }
            AppAction::EnableSelection(context) => {
                let had_selection = self.selection.count() > 0;
                let Some(active) = self.selection.set_mode(Some(context)) else {
                    return vec![];
                };
                let mut events = vec![SelectionEvent::SelectionModeChanged(active).into()];
                if had_selection {
                    events.push(SelectionEvent::SelectionChanged.into());
                }
                events
            }
            AppAction::CancelSelection => {
                if let Some(active) = self.selection.set_mode(None) {
                    vec![SelectionEvent::SelectionModeChanged(active).into()]
                } else {
                    vec![]
                }
            }
            AppAction::CreatePlaylist(playlist) => {
                let mut events = forward_action(
                    LoginAction::PrependOwnedPlaylist(playlist.clone().into()),
                    &mut self.logged_user,
                );
                let mut more_events = forward_action(
                    BrowserAction::PrependPlaylistsContent(vec![playlist]),
                    &mut self.browser,
                );
                events.append(&mut more_events);
                events
            }
            AppAction::UpdatePlaylistArt(id, art) => {
                forward_action(BrowserAction::UpdatePlaylistArt(id, art), &mut self.browser)
            }
            AppAction::UpdatePlaylistName(s) => {
                let mut events = forward_action(
                    LoginAction::UpdateUserPlaylist(s.clone()),
                    &mut self.logged_user,
                );
                let mut more_events =
                    forward_action(BrowserAction::UpdatePlaylistName(s), &mut self.browser);
                events.append(&mut more_events);
                events
            }
            AppAction::RemovePlaylist(id) => {
                let mut events = forward_action(
                    LoginAction::RemoveUserPlaylist(id.clone()),
                    &mut self.logged_user,
                );
                let mut more_events =
                    forward_action(BrowserAction::RemovePlaylist(id), &mut self.browser);
                events.append(&mut more_events);
                events
            }
            AppAction::BrowserAction(BrowserAction::SavePlaylist(playlist)) => {
                let mut events = forward_action(
                    LoginAction::PrependUserPlaylist(vec![PlaylistSummary {
                        id: playlist.rri.id.clone(),
                        title: playlist.title.clone(),
                    }]),
                    &mut self.logged_user,
                );
                let mut more_events =
                    forward_action(BrowserAction::SavePlaylist(playlist), &mut self.browser);
                events.append(&mut more_events);
                events
            }
            AppAction::BrowserAction(BrowserAction::UnsavePlaylist(id)) => {
                let mut events = forward_action(
                    LoginAction::RemoveUserPlaylist(id.clone()),
                    &mut self.logged_user,
                );
                let mut more_events =
                    forward_action(BrowserAction::UnsavePlaylist(id), &mut self.browser);
                events.append(&mut more_events);
                events
            }
            AppAction::LoginAction(LoginAction::Logout) => {
                let mut events =
                    forward_action(BrowserAction::ClearTracksLikedStatus, &mut self.browser);
                events.append(&mut forward_action(
                    LoginAction::Logout,
                    &mut self.logged_user,
                ));
                events
            }
            AppAction::PlaybackAction(a) => {
                let statuses: Vec<(String, bool)> = match &a {
                    PlaybackAction::LoadPagedSongs(_, page) => {
                        liked_statuses(&page.items).collect()
                    }
                    #[allow(deprecated)]
                    PlaybackAction::LoadSongs(tracks)
                    | PlaybackAction::LoadContextSongs(_, tracks) => {
                        liked_statuses(tracks).collect()
                    }
                    _ => vec![],
                };
                let mut events = if statuses.is_empty() {
                    vec![]
                } else {
                    forward_action(
                        BrowserAction::SetTracksLikedStatus(statuses),
                        &mut self.browser,
                    )
                };
                events.append(&mut forward_action(a, &mut self.playback));
                events
            }
            // As for all other actions, we forward them to the substates :)
            AppAction::BrowserAction(a) => forward_action(a, &mut self.browser),
            AppAction::SelectionAction(a) => forward_action(a, &mut self.selection),
            AppAction::LoginAction(a) => forward_action(a, &mut self.logged_user),
            AppAction::SettingsAction(a) => forward_action(a, &mut self.settings),
            _ => vec![],
        }
    }
}

impl AppState {
    fn queue_tracks(&mut self, tracks: Vec<Track>) -> Vec<AppEvent> {
        if tracks.is_empty() {
            return vec![];
        }
        if matches!(self.playback.current_device(), Device::Connect(_)) {
            let uris = tracks
                .into_iter()
                .map(|track| {
                    let uri = track.rri.uri;
                    let id = track.rri.id;
                    uri.unwrap_or_else(|| format!("spotify:track:{}", id))
                })
                .collect();
            return vec![
                PlaybackEvent::TracksQueuedRemote(uris).into(),
                AppEvent::NotificationShown(labels::ADDED_TO_QUEUE.clone()),
            ];
        }
        self.playback.queue(tracks);
        vec![
            PlaybackEvent::PlaylistChanged.into(),
            AppEvent::NotificationShown(labels::ADDED_TO_QUEUE.clone()),
        ]
    }
}

fn forward_action<A, E>(
    action: A,
    target: &mut impl UpdatableState<Action = A, Event = E>,
) -> Vec<AppEvent>
where
    A: Clone,
    E: Into<AppEvent>,
{
    target
        .update_with(Cow::Owned(action))
        .into_iter()
        .map(|e| e.into())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::models::make_track;
    use crate::app::state::{load_context, start_actions};

    #[test]
    fn an_update_is_announced_once_and_installed_only_when_there_is_one() {
        let mut state = AppState::new();
        // The action can come from outside at any time (D-Bus)
        assert!(state.update_state(AppAction::InstallUpdate).is_empty());

        let events = state.update_state(AppAction::SetUpdateStatus(UpdateStatus::Available));
        assert!(matches!(
            events[..],
            [AppEvent::UpdateStatusChanged(UpdateStatus::Available)]
        ));
        assert!(state
            .update_state(AppAction::SetUpdateStatus(UpdateStatus::Available))
            .is_empty());
        let events = state.update_state(AppAction::InstallUpdate);
        assert!(matches!(
            events[..],
            [AppEvent::UpdateInstallRequested(UpdateStatus::Available)]
        ));

        // Twice while it installs, or after it failed: nothing
        for status in [UpdateStatus::Installing, UpdateStatus::Failed] {
            state.update_state(AppAction::SetUpdateStatus(status));
            assert!(state.update_state(AppAction::InstallUpdate).is_empty());
        }

        state.update_state(AppAction::SetUpdateStatus(UpdateStatus::Installed));
        let events = state.update_state(AppAction::InstallUpdate);
        assert!(matches!(
            events[..],
            [AppEvent::UpdateInstallRequested(UpdateStatus::Installed)]
        ));
    }

    #[test]
    fn test_queue_and_dequeue_selection() {
        let mut state = AppState::new();
        let tracks = ["1", "2"].iter().map(|id| make_track(id)).collect();
        state.update_state(
            PlaybackAction::LoadContextSongs(crate::app::SongsSource::Album("a".into()), tracks)
                .into(),
        );
        state.update_state(PlaybackAction::Load("1".to_string()).into());
        state.update_state(AppAction::EnableSelection(SelectionContext::Default));
        state.update_state(
            SelectionAction::Select(vec![make_track("a"), make_track("a"), make_track("b")]).into(),
        );

        let events = state.update_state(AppAction::QueueSelection);
        assert!(events
            .iter()
            .any(|e| matches!(e, AppEvent::NotificationShown(_))));
        assert!(!state.selection.is_selection_enabled());
        state.update_state(AppAction::QueueTracks {
            tracks: vec![make_track("a")],
        });
        assert_eq!(state.playback.upcoming_ids(), ["1", "a", "b", "a", "2"]);

        state.update_state(AppAction::EnableSelection(SelectionContext::Queue));
        let key = state.playback.upcoming_keys()[2];
        let track = state.playback.view_track(key).unwrap();
        state.update_state(SelectionAction::SelectKeyed(vec![(key.to_string(), track)]).into());
        assert_eq!(state.selection.count(), 1);
        state.update_state(AppAction::DequeueSelection);
        assert_eq!(state.playback.upcoming_ids(), ["1", "a", "b", "2"]);
    }

    #[test]
    fn test_start_actions_replace_the_queue_and_play_the_first_track() {
        let mut state = AppState::new();
        let album = crate::app::SongsSource::Album("a".into());
        let ids: Vec<String> = (0..20).map(|i| i.to_string()).collect();
        let start = |shuffle| {
            let tracks = ids.iter().map(|id| make_track(id)).collect();
            let load = PlaybackAction::LoadContextSongs(album.clone(), tracks);
            start_actions(shuffle, load_context(album.clone(), Some("A".into()), load))
        };
        state.update_state(AppAction::QueueTracks {
            tracks: vec![make_track("q")],
        });

        for action in start(false) {
            state.update_state(action);
        }
        assert_eq!(state.playback.upcoming_ids(), ids);
        assert!(state.playback.is_playing());

        for action in start(true) {
            state.update_state(action);
        }
        let upcoming = state.playback.upcoming_ids();
        assert!(state.playback.is_shuffled());
        assert_eq!(upcoming.len(), 20);
        assert_ne!(upcoming, ids);
    }

    #[test]
    fn test_queue_tracks_on_connect_device_emits_remote_queue_event() {
        use crate::app::models::{Device as ConnectDevice, DeviceKind};
        use crate::app::state::Device;

        let mut state = AppState::new();
        state.update_state(
            PlaybackAction::SwitchDevice(Device::Connect(ConnectDevice {
                id: "speaker-1".to_string(),
                label: "Living Room".to_string(),
                kind: DeviceKind::Speaker,
                is_active: true,
                volume_percent: Some(50),
            }))
            .into(),
        );

        let mut t1 = make_track("t1");
        t1.rri.uri = Some("spotify:track:t1".to_string());
        let t2 = make_track("t2");

        let events = state.update_state(AppAction::QueueTracks {
            tracks: vec![t1, t2],
        });

        assert!(events.iter().any(|e| matches!(
            e,
            AppEvent::PlaybackEvent(PlaybackEvent::TracksQueuedRemote(uris))
                if uris == &["spotify:track:t1".to_string(), "spotify:track:t2".to_string()]
        )));
        assert!(events
            .iter()
            .any(|e| matches!(e, AppEvent::NotificationShown(_))));
    }

    #[test]
    fn a_link_from_outside_asks_to_open_it_songs_included() {
        // A song link from outside used to open nothing: "Failed to open link!"
        let mut state = AppState::new();
        let song = state.update_state(AppAction::OpenLink(
            "https://open.spotify.com/intl-pt/track/6V961El0b1aLA0HAFuuab9?si=x".into(),
        ));
        assert!(
            matches!(&song[..], [AppEvent::LinkOpenRequested(SpotifyLink::Track(id))]
                if id == "6V961El0b1aLA0HAFuuab9"),
            "{:?}",
            song
        );
        let album = state.update_state(AppAction::OpenLink("spotify:album:abc".into()));
        assert!(
            matches!(&album[..], [AppEvent::LinkOpenRequested(SpotifyLink::Album(id))] if id == "abc"),
            "{:?}",
            album
        );
        let junk = state.update_state(AppAction::OpenLink("https://example.com".into()));
        assert!(
            matches!(&junk[..], [AppEvent::NotificationShown(_)]),
            "{:?}",
            junk
        );
    }

    #[test]
    fn a_like_from_outside_asks_the_player_bar_to_toggle_it() {
        // D-Bus ToggleLiked (a bar widget's heart) goes through the same
        // toggle as the player bar's own heart
        let mut state = AppState::new();
        let events = state.update_state(AppAction::ToggleCurrentTrackLike);
        assert!(
            matches!(&events[..], [AppEvent::CurrentTrackLikeToggleRequested]),
            "{:?}",
            events
        );
    }
}
