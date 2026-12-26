#[macro_export]
macro_rules! resource {
    ($resource:expr) => {
        concat!("/io/github/gusthanks/Canto", $resource)
    };
}

use gettextrs::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::future::Future;
use std::sync::Arc;

use crate::app::models::Track;
use crate::app::state::Undo;
use crate::app::{
    load, playlist_actions, AppAction, AppEvent, AppModel, BrowserAction, Dispatcher,
};
use canto_api::{ApiService, DomainError, Load, LoadPriority};

mod pages;
pub use pages::*;

mod widgets;
pub use widgets::*;

mod shell;
pub use shell::*;

mod player_notifier;
pub use player_notifier::PlayerNotifier;

mod queue_loader;
pub use queue_loader::{fetch_queue_page, keep_last_played, queue_source_tracks, QueueLoader};

mod app_update;
pub use app_update::{AppUpdate, UpdateBanner, TAKEOVER_ENV};

mod constants;
pub use constants::*;

pub mod utils;

pub mod popup_fit;

pub mod labels;

pub mod clipboard_link;
pub use clipboard_link::{copy_link_to_clipboard, is_app_copied_link, remember_app_copied_link};

pub mod scrobbler;
pub use scrobbler::ScrobblerController;

pub mod lastfm_love;
pub use lastfm_love::LastFmLove;

mod play_in_album;
pub use play_in_album::play_in_album_actions;

pub mod sleep_timer;
pub use sleep_timer::{
    SleepTimerController, SleepTimerListener, SleepTimerMode, SleepTimerSnapshot,
};

pub mod track_radio;
pub use track_radio::{start_track_radio, SmartQueueController};

pub mod visual_bridge;
pub use visual_bridge::VisualBridge;

pub mod level_bars;
pub use level_bars::LevelBarsListener;

#[cfg(test)]
mod gtk_tests;

// without this the builder doesn't seen to know about the custom widgets
pub fn expose_custom_widgets() {
    shell::playback::expose_widgets();
    shell::command_palette::expose_widgets();
    widgets::selection::expose_widgets();
    widgets::drawer::expose_widgets();
    shell::headerbar::expose_widgets();
    shell::device_selector::expose_widgets();
    widgets::details_page::expose_widgets();
    widgets::segmented_button::expose_widgets();
    shell::window::expose_widgets();
    shell::utility_panel::expose_widgets();
    pages::lyrics::expose_widgets();
    shell::layout::expose_widgets();
}

/// Run an api call that needs no scheduling tag (a mutation).
pub fn dispatch_api_call<F, C>(dispatcher: &Dispatcher, call: C)
where
    C: 'static + Send + Clone + FnOnce() -> F,
    F: Send + Future<Output = Result<AppAction, DomainError>>,
{
    dispatch_api_call_many(dispatcher, move || async { call().await.map(|a| vec![a]) })
}

/// As [`dispatch_api_call`], for several actions.
pub fn dispatch_api_call_many<F, C>(dispatcher: &Dispatcher, call: C)
where
    C: 'static + Send + Clone + FnOnce() -> F,
    F: 'static + Send + Future<Output = Result<Vec<AppAction>, DomainError>>,
{
    spawn_api_call(dispatcher, call)
}

/// Puts back what a notice's "Undo" button stands for (`AppAction::ShowUndo`).
pub fn run_undo(app_model: &AppModel, dispatcher: &Dispatcher, undo: Undo) {
    match undo {
        Undo::SaveTracks(tracks) => {
            let api = app_model.api();
            dispatch_api_call(dispatcher, move || async move {
                let ids = tracks.iter().map(|track| track.rri.id.clone()).collect();
                api.save_tracks(ids).await?;
                Ok(BrowserAction::SaveTracks(tracks).into())
            });
        }
        // Says "Added to <playlist>" when done, as any add does
        Undo::AddTracksToPlaylist(id, tracks) => {
            add_tracks_to_playlist(app_model, dispatcher, id, tracks, None);
        }
    }
}

pub fn add_tracks_to_playlist(
    app_model: &AppModel,
    dispatcher: &Dispatcher,
    id: String,
    tracks: Vec<Track>,
    then: Option<AppAction>,
) {
    let api = app_model.api();
    let state = app_model.get_state();
    let lacks_cover = playlist_actions::playlist_lacks_cover(&state, &id);
    let title = playlist_actions::playlist_title(&state, &id).unwrap_or_default();
    drop(state);
    let cover_dispatcher = dispatcher.clone();
    let tag = load::visible();
    dispatch_api_call_many(dispatcher, move || async move {
        let added = playlist_actions::add_tracks_to_playlist(&api, &id, tracks, tag).await?;
        let mut actions: Vec<AppAction> = then.into_iter().collect();
        if added.tracks.is_empty() {
            actions.push(AppAction::ShowNotification(
                labels::already_in_playlist_label(&title),
            ));
            return Ok(actions);
        }
        if lacks_cover {
            refresh_playlist_cover(&cover_dispatcher, api, id.clone(), true);
        }
        actions.push(BrowserAction::AddTracksToPlaylist(id, added.tracks).into());
        actions.push(AppAction::ShowNotification(if added.skipped == 0 {
            labels::added_to_playlist_label(&title)
        } else {
            labels::added_to_playlist_skipping_label(&title, added.skipped)
        }));
        Ok(actions)
    })
}

pub fn upload_playlist_cover(
    dispatcher: &Dispatcher,
    api: Arc<ApiService>,
    id: String,
    cover: Vec<u8>,
) {
    let tag = load::visible();
    dispatch_api_call_many(dispatcher, move || async move {
        match playlist_actions::upload_playlist_cover(&api, id.clone(), cover, tag).await {
            Ok(actions) => Ok(actions),
            Err(e) => {
                error!("could not upload the cover of playlist {id}: {e}");
                Ok(vec![AppAction::ShowNotification(gettext(
                    // translators: This notification is shown when uploading the cover of a playlist failed.
                    "The playlist's cover could not be uploaded.",
                ))])
            }
        }
    })
}

pub fn refresh_playlist_cover(
    dispatcher: &Dispatcher,
    api: Arc<ApiService>,
    id: String,
    poll: bool,
) {
    dispatch_api_call_many(dispatcher, move || async move {
        Ok(playlist_actions::refresh_playlist_cover(&api, id, poll).await)
    })
}

/// Run an api read for the current page, tagged [`LoadPriority::Visible`].
///
/// Built here rather than inside the closure, so a read issued just before a
/// navigation cannot pick up the new epoch and compete with the page the user
/// moved to.
pub fn dispatch_api_read<F, C>(dispatcher: &Dispatcher, call: C)
where
    C: 'static + Send + Clone + FnOnce(Load) -> F,
    F: Send + Future<Output = Result<AppAction, DomainError>>,
{
    dispatch_api_read_many(dispatcher, move |load| async move {
        call(load).await.map(|a| vec![a])
    })
}

/// As [`dispatch_api_read`], for several actions.
pub fn dispatch_api_read_many<F, C>(dispatcher: &Dispatcher, call: C)
where
    C: 'static + Send + Clone + FnOnce(Load) -> F,
    F: 'static + Send + Future<Output = Result<Vec<AppAction>, DomainError>>,
{
    let load = load::at(LoadPriority::Visible);
    spawn_api_call(dispatcher, move || call(load))
}

pub fn dispatch_api_read_with_fallback<F, C, OnFail>(
    dispatcher: &Dispatcher,
    call: C,
    on_fail: OnFail,
) where
    C: 'static + Send + Clone + FnOnce(Load) -> F,
    F: 'static + Send + Future<Output = Result<AppAction, DomainError>>,
    OnFail: 'static + Send + FnOnce() -> AppAction,
{
    let load = load::at(LoadPriority::Visible);
    let dispatcher = dispatcher.clone();
    tokio::spawn(async move {
        let (mut actions, outcome) = resolve_api_call(move || {
            let call = call.clone();
            async move { call(load).await.map(|a| vec![a]) }
        })
        .await;
        if outcome != CallOutcome::Done {
            actions.push(on_fail());
        }
        dispatcher.dispatch_many(actions);
    });
}

/// A page's own first read. When it fails the page is told
/// ([`BrowserAction::PageLoadFailed`] with `page`, the page's `load_key`), so
/// it can offer to try again instead of staying on its placeholders.
///
/// A read that only waits (no token yet) is not a failure: the page loads
/// once the login completes.
pub fn dispatch_page_read<F, C>(dispatcher: &Dispatcher, page: String, call: C)
where
    C: 'static + Send + Clone + FnOnce(Load) -> F,
    F: 'static + Send + Future<Output = Result<AppAction, DomainError>>,
{
    let load = load::at(LoadPriority::Visible);
    let dispatcher = dispatcher.clone();
    tokio::spawn(async move {
        let (mut actions, outcome) = resolve_api_call(move || {
            let call = call.clone();
            async move { call(load).await.map(|a| vec![a]) }
        })
        .await;
        if outcome == CallOutcome::Failed {
            actions.push(BrowserAction::PageLoadFailed(page).into());
        }
        dispatcher.dispatch_many(actions);
    });
}

fn spawn_api_call<F, C>(dispatcher: &Dispatcher, call: C)
where
    C: 'static + Send + Clone + FnOnce() -> F,
    F: 'static + Send + Future<Output = Result<Vec<AppAction>, DomainError>>,
{
    let dispatcher = dispatcher.clone();
    tokio::spawn(async move {
        dispatcher.dispatch_many(resolve_api_call(call).await.0);
    });
}

/// How an api call ended, after any internal auth retry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CallOutcome {
    Done,
    /// Not sent: there is no token yet, or the read was shed under load.
    NotSent,
    Failed,
}

/// Resolves an api call to the actions it produces, alongside how the
/// underlying call ended.
async fn resolve_api_call<F, C>(call: C) -> (Vec<AppAction>, CallOutcome)
where
    C: Clone + FnOnce() -> F,
    F: Future<Output = Result<Vec<AppAction>, DomainError>>,
{
    let first_call = call.clone();
    let result = first_call().await;
    match result {
        Ok(actions) => (actions, CallOutcome::Done),
        Err(DomainError::NoToken) => (vec![], CallOutcome::NotSent),
        Err(DomainError::Shed) => (vec![], CallOutcome::NotSent),
        Err(DomainError::AuthExpired) => {
            let retried = call().await;
            let outcome = if retried.is_ok() {
                CallOutcome::Done
            } else {
                CallOutcome::Failed
            };
            (retried.unwrap_or_default(), outcome)
        }
        Err(DomainError::RateLimited { .. }) => {
            error!("Spotify API error: rate limited");
            (
                vec![AppAction::ShowNotification(gettext(
                    // translators: This notification is shown when Spotify throttles requests.
                    "Rate limited by Spotify. Please wait a moment and try again.",
                ))],
                CallOutcome::Failed,
            )
        }
        Err(err) => {
            // "Simulate Offline" surfaces as a network error in debug builds;
            // the connection-lost banner already covers it, so skip the toast.
            #[cfg(debug_assertions)]
            if canto_api::is_simulate_offline() {
                return (vec![], CallOutcome::Failed);
            }
            error!("Spotify API error: {}", err);
            (
                vec![AppAction::ShowNotification(gettext(
                    // translators: This notification is the default message for unhandled errors. Logs refer to console output.
                    "An error occured. Check logs for details!",
                ))],
                CallOutcome::Failed,
            )
        }
    }
}

thread_local!(static CSS_ADDED: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new()));

pub fn display_add_css_provider(resource: &'static str) {
    CSS_ADDED.with(|set| {
        if set.borrow().contains(resource) {
            return;
        }

        set.borrow_mut().insert(resource);

        let provider = gtk::CssProvider::new();
        provider.load_from_resource(resource);

        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().unwrap(),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });
}

pub trait EventListener {
    fn on_event(&mut self, _: &AppEvent) {}
}

pub trait Component {
    fn get_root_widget(&self) -> &gtk::Widget;

    fn get_children(&mut self) -> Option<&mut Vec<Box<dyn EventListener>>> {
        None
    }

    fn broadcast_event(&mut self, event: &AppEvent) {
        if let Some(children) = self.get_children() {
            for child in children.iter_mut() {
                child.on_event(event);
            }
        }
    }
}

pub trait ListenerComponent: Component + EventListener {}
impl<T> ListenerComponent for T where T: Component + EventListener {}
