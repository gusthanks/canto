use std::cell::{Cell, Ref};
use std::ops::Deref;
use std::rc::Rc;

use gettextrs::gettext;

use crate::app::components::{
    dispatch_api_read, dispatch_page_read, playing_card, CardFilter, CardLayout, CardListComponent,
    CardListModel, CardListPageModel, CardSize, ImageShape, PlayingCard, SortOrder,
};
use crate::app::models::*;
use crate::app::state::HomeState;
use crate::app::{
    AppAction, AppEvent, AppModel, BrowserAction, BrowserEvent, Dispatcher, ListStore,
    PaginationTarget,
};

const OWNED_FILTER: &str = "owned";
const FOLLOWED_FILTER: &str = "followed";

pub struct SavedPlaylistsModel {
    app_model: Rc<AppModel>,
    dispatcher: Dispatcher,
}

impl SavedPlaylistsModel {
    pub fn new(app_model: Rc<AppModel>, dispatcher: Dispatcher) -> Self {
        Self {
            app_model,
            dispatcher,
        }
    }

    fn state(&self) -> Option<Ref<'_, HomeState>> {
        self.app_model.map_state_opt(|s| s.browser.home_state())
    }
}

impl CardListModel for SavedPlaylistsModel {
    fn playing_card(&self) -> PlayingCard {
        playing_card(&self.app_model.get_state().playback)
    }

    fn get_store(&self) -> Option<impl Deref<Target = ListStore<CardModel>> + '_> {
        Some(Ref::map(self.state()?, |s| &s.playlists))
    }

    fn refresh(&self) {
        let api = self.app_model.api();
        if let Some(state) = self.state() {
            let batch_size = state.next_playlists_page.batch_size;
            drop(state);
            let card_px = crate::app::components::utils::decode_px(
                crate::app::models::CardSize::Large.pixel_size(),
            );
            dispatch_page_read(&self.dispatcher, self.load_key(), move |tag| async move {
                let page = api.get_saved_playlists(0, batch_size, tag).await?;
                let warm: Vec<(String, i32, i32)> = page
                    .items
                    .iter()
                    .filter_map(|playlist| {
                        playlist
                            .art
                            .best_for_width(crate::app::components::card::IMAGE_SIZE)
                            .map(|url| (url.to_owned(), card_px, card_px))
                    })
                    .take(18)
                    .collect();
                api.warm_cached_images(warm);
                Ok(BrowserAction::SetPlaylistsContent(page.items).into())
            });
        }
    }

    fn has_items(&self) -> bool {
        self.get_store().map(|s| s.len() > 0).unwrap_or(false)
    }

    fn has_more(&self) -> bool {
        self.state()
            .map(|s| s.next_playlists_page.next_offset.is_some())
            .unwrap_or(false)
    }

    fn load_more(&self) {
        let api = self.app_model.api();
        let state = match self.state() {
            Some(s) => s,
            None => return,
        };
        let batch_size = state.next_playlists_page.batch_size;
        let offset = match state.next_playlists_page.next_offset {
            Some(o) => o,
            None => return,
        };
        drop(state);

        self.app_model
            .update_state(BrowserAction::ConsumeNextPage(PaginationTarget::SavedPlaylists).into());

        dispatch_api_read(&self.dispatcher, move |tag| async move {
            api.get_saved_playlists(offset, batch_size, tag)
                .await
                .map(|page| BrowserAction::AppendPlaylistsContent(page.items).into())
        });
    }

    fn open_item(&self, id: String) {
        self.dispatcher.dispatch(AppAction::ViewPlaylist(id));
    }

    fn image_shape(&self) -> ImageShape {
        ImageShape::Square
    }

    fn filter_options(&self) -> Vec<FilterOption> {
        vec![
            // translators: Filter of the saved playlists: shows all of them.
            FilterOption::all(gettext("All")),
            // translators: Filter of the saved playlists: shows only those the user created.
            FilterOption::new(gettext("Created"), OWNED_FILTER),
            // translators: Filter of the saved playlists: shows only those made by others, which the user follows.
            FilterOption::new(gettext("Followed"), FOLLOWED_FILTER),
        ]
    }

    fn resolve_filter(&self, category: &str) -> Option<CardFilter> {
        let user = self.app_model.get_state().logged_user.user.clone()?;
        match category {
            OWNED_FILTER => Some(CardFilter::OwnedBy(user)),
            FOLLOWED_FILTER => Some(CardFilter::NotOwnedBy(user)),
            _ => None,
        }
    }
}

impl CardListPageModel for SavedPlaylistsModel {
    fn page_id(&self) -> &str {
        "playlists"
    }
    fn empty_title(&self) -> String {
        gettext("You have no saved playlists.")
    }
    fn empty_description(&self) -> String {
        gettext("Your playlists will be shown here.")
    }

    fn card_destination(
        &self,
        card: &crate::app::models::CardModel,
    ) -> Option<crate::app::components::navigation_panel::NavigationPanelDestination> {
        use crate::app::components::navigation_panel::NavigationPanelDestination;
        Some(NavigationPanelDestination::Playlist(
            crate::app::models::PlaylistSummary {
                id: card.id(),
                title: card.title(),
            },
        ))
    }

    fn available_sort_orders(&self) -> &[SortOrder] {
        &[
            SortOrder::RecentlyAdded,
            SortOrder::Alphabetic,
            SortOrder::Creator,
            SortOrder::Random,
        ]
    }

    fn should_refresh(&self, event: &AppEvent) -> bool {
        matches!(
            event,
            AppEvent::BrowserEvent(BrowserEvent::SavedPlaylistsUpdated)
        )
    }
}

pub type SavedPlaylists = CardListComponent<SavedPlaylistsModel>;

pub fn make_saved_playlists(
    model: SavedPlaylistsModel,
    shared_layout: Rc<Cell<CardLayout>>,
    shared_size: Rc<Cell<CardSize>>,
    dispatcher: Dispatcher,
) -> SavedPlaylists {
    CardListComponent::new(Rc::new(model), shared_layout, shared_size, dispatcher)
}

impl crate::app::ProvidesApi for SavedPlaylistsModel {
    fn api_service(&self) -> std::sync::Arc<canto_api::ApiService> {
        self.app_model.api()
    }
}
