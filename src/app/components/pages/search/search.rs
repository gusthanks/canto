use gettextrs::gettext;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::CompositeTemplate;
use std::cell::Cell;
use std::ops::Deref;
use std::rc::Rc;

use crate::app::components::utils::Debouncer;
use crate::app::components::widgets::card_list::card_view_menu::CardViewMenu;
use crate::app::components::{
    build_song_menu_popover, display_add_css_provider, track_menu, CardLayout, CardList,
    CardListModel, CardSize, CardWidget, Component, DetailsPageModel, EventListener, ImageShape,
    MenuHooks, PageHeader, SortOrder, TrackList, TrackListModel, CLAMP_MAX_SIZE,
};
use crate::app::models::{CardModel, SearchType, Track};
use crate::app::state::{AppEvent, BrowserEvent};
use crate::app::{AppModel, Dispatcher, ListStore};

use super::{SearchResultsModel, SearchScopeCardsModel, SearchScopeTracksModel};

/// Stack page names for the different result presentations.
const PAGE_ALL: &str = "all";
const PAGE_CARDS: &str = "cards";
const PAGE_TRACKS: &str = "tracks";
/// Shown in place of the three above when a search found nothing.
const PAGE_EMPTY: &str = "empty";

/// Debounce (ms) between the last keystroke and firing a search.
const SEARCH_DEBOUNCE_MS: u32 = 600;

/// Rows shown per section in the combined view before "Show All".
const SECTION_MAX_ROWS: u32 = 2;
/// Bottom margin (px) below each section's card grid.
const SECTION_BOTTOM_MARGIN: i32 = 32;
/// Spacing (px) between sections in the combined view.
const SECTION_SPACING: i32 = 16;

mod imp {

    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/io/github/gusthanks/Canto/components/search.ui")]
    pub struct SearchResultsWidget {
        #[template_child]
        pub search_bar: TemplateChild<libadwaita::Clamp>,

        #[template_child]
        pub search_entry: TemplateChild<gtk::SearchEntry>,

        #[template_child]
        pub filter_button: TemplateChild<gtk::MenuButton>,

        #[template_child]
        pub filter_popover: TemplateChild<gtk::Popover>,

        #[template_child]
        pub filter_artists: TemplateChild<gtk::ToggleButton>,

        #[template_child]
        pub filter_albums: TemplateChild<gtk::ToggleButton>,

        #[template_child]
        pub filter_playlists: TemplateChild<gtk::ToggleButton>,

        #[template_child]
        pub filter_songs: TemplateChild<gtk::ToggleButton>,

        #[template_child]
        pub status_page: TemplateChild<libadwaita::StatusPage>,

        #[template_child]
        pub search_results: TemplateChild<gtk::ScrolledWindow>,

        #[template_child]
        pub results_box: TemplateChild<gtk::Box>,

        /// Guard flag to prevent re-entrant filter toggle signals.
        pub filter_updating: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SearchResultsWidget {
        const NAME: &'static str = "SearchResultsWidget";
        type Type = super::SearchResultsWidget;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SearchResultsWidget {}
    impl BoxImpl for SearchResultsWidget {}

    impl WidgetImpl for SearchResultsWidget {
        fn grab_focus(&self) -> bool {
            self.search_entry.grab_focus()
        }
    }
}

glib::wrapper! {
    pub struct SearchResultsWidget(ObjectSubclass<imp::SearchResultsWidget>) @extends gtk::Widget, gtk::Box,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Default for SearchResultsWidget {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchResultsWidget {
    pub fn new() -> Self {
        glib::Object::new()
    }

    pub fn connect_search_updated<F>(&self, f: F)
    where
        F: Fn(String) + 'static,
    {
        self.imp().search_entry.connect_changed(clone!(
            #[weak(rename_to = _self)]
            self,
            move |s| {
                let query = s.text();
                let query = query.as_str();
                _self.imp().status_page.set_visible(query.is_empty());
                _self.imp().search_results.set_visible(!query.is_empty());
                if !query.is_empty() {
                    f(query.to_string());
                }
            }
        ));
    }

    /// The filter toggle buttons paired with the scope they select.
    fn filter_buttons(&self) -> [(gtk::ToggleButton, SearchType); 4] {
        let imp = self.imp();
        [
            ((*imp.filter_artists).clone(), SearchType::Artists),
            ((*imp.filter_albums).clone(), SearchType::Albums),
            ((*imp.filter_playlists).clone(), SearchType::Playlists),
            ((*imp.filter_songs).clone(), SearchType::Tracks),
        ]
    }

    /// Wire the filter popover toggle buttons. The callback receives the chosen
    /// filter (`None` when the active button is toggled off, returning to the
    /// combined "All" view).
    pub fn connect_filter_selected<F>(&self, f: F)
    where
        F: Fn(Option<SearchType>) + 'static,
    {
        let f = Rc::new(f);

        for (button, filter) in self.filter_buttons() {
            let f = Rc::clone(&f);
            button.connect_toggled(clone!(
                #[weak(rename_to = widget)]
                self,
                move |btn| {
                    if widget.imp().filter_updating.get() {
                        return;
                    }
                    widget.imp().filter_updating.set(true);
                    if btn.is_active() {
                        // Deactivate all other buttons.
                        for (other, _) in widget.filter_buttons() {
                            if &other != btn {
                                other.set_active(false);
                            }
                        }
                        widget.imp().filter_popover.popdown();
                        f(Some(filter));
                    } else {
                        // Toggled off - go back to "All" view.
                        widget.imp().filter_popover.popdown();
                        f(None);
                    }
                    widget.imp().filter_updating.set(false);
                }
            ));
        }
    }

    /// Visually indicate which filter is active on the popover and the button.
    pub fn set_active_filter(&self, filter: Option<SearchType>) {
        let imp = self.imp();
        imp.filter_updating.set(true);
        for (button, this_filter) in self.filter_buttons() {
            button.set_active(filter == Some(this_filter));
        }
        // Highlight the filter button itself when a scope is active.
        if filter.is_some() {
            imp.filter_button.add_css_class("accent");
        } else {
            imp.filter_button.remove_css_class("accent");
        }
        imp.filter_updating.set(false);
    }

    pub fn connect_edge_reached<F>(&self, f: F)
    where
        F: Fn() + 'static,
    {
        self.imp()
            .search_results
            .connect_edge_reached(move |_, pos| {
                if pos == gtk::PositionType::Bottom {
                    f();
                }
            });
    }
}

/// A simple model adapter that allows CardList to display a search section.
struct SearchSectionModel {
    store: ListStore<CardModel>,
    shape: ImageShape,
    on_activated: Box<dyn Fn(String)>,
    api_service: std::sync::Arc<canto_api::ApiService>,
}

impl crate::app::ProvidesApi for SearchSectionModel {
    fn api_service(&self) -> std::sync::Arc<canto_api::ApiService> {
        self.api_service.clone()
    }
}

impl CardListModel for SearchSectionModel {
    fn get_store(&self) -> Option<impl Deref<Target = ListStore<CardModel>> + '_> {
        Some(&self.store)
    }

    fn load_more(&self) {}
    fn refresh(&self) {}

    fn has_items(&self) -> bool {
        self.store.len() > 0
    }

    fn open_item(&self, id: String) {
        (self.on_activated)(id);
    }

    fn image_shape(&self) -> ImageShape {
        self.shape
    }
}

/// Creates a section header row with a larger label and a "Show All" button.
fn make_section_header(text: &str, filter: SearchType, model: &Rc<SearchResultsModel>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);

    let label = gtk::Label::builder()
        .label(text)
        .halign(gtk::Align::Start)
        .hexpand(true)
        .css_classes(["title-2"])
        .build();
    row.append(&label);

    let show_all_btn = gtk::Button::builder()
        .label(&gettext("Show All"))
        .halign(gtk::Align::End)
        .valign(gtk::Align::Center)
        .has_frame(false)
        .css_classes(["flat", "accent"])
        .build();
    show_all_btn.connect_clicked(clone!(
        #[weak]
        model,
        move |_| model.set_filter(Some(filter))
    ));
    row.append(&show_all_btn);

    row
}

/// Build one section of the combined view (header + row-limited card grid),
/// append it to `container`, and return the header with the bound card list.
fn build_section(
    container: &gtk::Box,
    title: &str,
    filter: SearchType,
    section: &Rc<SearchSectionModel>,
    model: &Rc<SearchResultsModel>,
    layout: CardLayout,
    size: CardSize,
) -> (gtk::Box, Rc<CardList>) {
    let header = make_section_header(title, filter, model);
    container.append(&header);
    let card_list = Rc::new(CardList::new());
    container.append(card_list.widget());
    card_list.bind(section, layout, size);
    card_list.set_max_rows(Some(SECTION_MAX_ROWS));
    card_list.widget().set_margin_bottom(SECTION_BOTTOM_MARGIN);
    (header, card_list)
}

/// The page a search with no result shows, in place of headers over nothing
fn build_empty_page() -> libadwaita::StatusPage {
    libadwaita::StatusPage::builder()
        .icon_name("system-search-symbolic")
        // translators: Title of the search page when a search found nothing.
        .title(gettext("No Results Found"))
        // translators: Shown under "No Results Found" on the search page.
        .description(gettext("Check the spelling or try other words."))
        .vexpand(true)
        .build()
}

/// The track at a card, from the section that holds its data
fn track_of_card(section: &SearchSectionModel, card: &CardWidget) -> Option<Track> {
    let id = card.card_id();
    if id.is_empty() {
        return None;
    }
    let card_model = section.store.iter().find(|c| c.id() == id)?;
    let track = card_model
        .data()
        .and_then(|d| d.downcast_ref::<Track>().cloned());
    track
}

/// Right click on a track card opens the same menu as a track row: queue,
/// radio, add to playlist, like, album, artists, link and details.
fn attach_track_card_menu(
    anchor: &gtk::Box,
    card_list: &CardList,
    section: &Rc<SearchSectionModel>,
    app_model: Rc<AppModel>,
    dispatcher: Dispatcher,
) {
    let page_model = Rc::new(DetailsPageModel::new_without_id(app_model, dispatcher));
    let flowbox = card_list.flowbox().clone();
    let section = Rc::downgrade(section);
    let anchor = anchor.downgrade();
    let click = gtk::GestureClick::builder()
        .button(gdk::BUTTON_SECONDARY)
        .build();
    click.connect_pressed(move |gesture, _, x, y| {
        let (Some(section), Some(anchor)) = (section.upgrade(), anchor.upgrade()) else {
            return;
        };
        let Some(flowbox) = gesture.widget().and_downcast::<gtk::FlowBox>() else {
            return;
        };
        let Some(card) = flowbox
            .child_at_pos(x as i32, y as i32)
            .and_then(|child| child.child())
            .and_downcast::<CardWidget>()
        else {
            return;
        };
        let Some(track) = track_of_card(&section, &card) else {
            return;
        };
        let Some(at) =
            flowbox.compute_point(&anchor, &gtk::graphene::Point::new(x as f32, y as f32))
        else {
            return;
        };
        gesture.set_state(gtk::EventSequenceState::Claimed);

        let actions = page_model.track_actions(&track, None);
        let like = gio::SimpleAction::new("like", None);
        like.connect_activate(clone!(
            #[strong]
            page_model,
            #[strong]
            track,
            move |_, _| page_model.toggle_track_like(track.clone())
        ));
        actions.add_action(&like);
        // The menu's items activate "song.*" on the card
        card.insert_action_group("song", Some(&actions));

        let liked = page_model.is_song_liked(&track.rri.id);
        let menu = track_menu(&track, None, liked, None);
        let hooks = MenuHooks {
            opening: Rc::new(|| {}),
            picker: Rc::new(clone!(
                #[strong]
                page_model,
                #[strong]
                track,
                move || page_model.playlist_picker(&track)
            )),
        };
        let popover = build_song_menu_popover(
            card.upcast_ref(),
            &menu,
            Some(hooks),
            Some(actions.upcast()),
        );
        // Parented like the library's context menu: to a Box, at the click
        popover.set_parent(&anchor);
        popover.connect_closed(|popover| {
            // After the click on an item has run its action
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        crate::app::components::popup_fit::popup_at(&popover, at.x() as f64, at.y() as f64);
    });
    flowbox.add_controller(click);
}

/// Replaces the contents of a ListStore. `ListStore::replace_all` takes `&mut
/// self`, so we operate on a cheap clone (the store is a shared GObject handle).
fn replace_store_contents(store: &ListStore<CardModel>, items: Vec<CardModel>) {
    store.clone().replace_all(items.into_iter());
}

pub struct SearchResults {
    widget: SearchResultsWidget,
    model: Rc<SearchResultsModel>,
    track_section: Rc<SearchSectionModel>,
    artist_section: Rc<SearchSectionModel>,
    album_section: Rc<SearchSectionModel>,
    playlist_section: Rc<SearchSectionModel>,
    track_card_list: Rc<CardList>,
    artist_card_list: Rc<CardList>,
    album_card_list: Rc<CardList>,
    playlist_card_list: Rc<CardList>,
    /// The headers of the four sections above, in the same order
    section_headers: [gtk::Box; 4],
    scope_cards_model: Rc<SearchScopeCardsModel>,
    scope_tracks_model: Rc<SearchScopeTracksModel>,
    scope_card_list: Rc<CardList>,
    content_stack: gtk::Stack,
    view_menu: CardViewMenu,
    layout: Rc<Cell<CardLayout>>,
    size: Rc<Cell<CardSize>>,
    debouncer: Debouncer,
    children: Vec<Box<dyn EventListener>>,
    header: PageHeader,
}

impl SearchResults {
    pub fn new(
        model: SearchResultsModel,
        layout: Rc<Cell<CardLayout>>,
        size: Rc<Cell<CardSize>>,
        dispatcher: Dispatcher,
        header: PageHeader,
    ) -> Self {
        display_add_css_provider(resource!("/components/search.css"));

        let model = Rc::new(model);
        let widget = SearchResultsWidget::new();

        // Move the search bar into the shared header as this screen's title.
        let search_bar = widget.imp().search_bar.get();
        widget.remove(&search_bar);
        header.set_title_widget(&search_bar);

        // --- Combined ("all") view: Tracks / Artists / Albums sections ---
        let all_box = gtk::Box::new(gtk::Orientation::Vertical, SECTION_SPACING);

        let section_api_service = model.app_model().api();

        let track_section = Rc::new(SearchSectionModel {
            store: ListStore::new(),
            shape: ImageShape::Square,
            // Tracks need the full Track, so activation is wired
            // separately via connect_child_activated below rather than by id.
            on_activated: Box::new(|_| {}),
            api_service: section_api_service.clone(),
        });
        let artist_section = Rc::new(SearchSectionModel {
            store: ListStore::new(),
            shape: ImageShape::Round,
            on_activated: Box::new(clone!(
                #[weak]
                model,
                move |id| model.open_artist(id)
            )),
            api_service: section_api_service.clone(),
        });
        let album_section = Rc::new(SearchSectionModel {
            store: ListStore::new(),
            shape: ImageShape::Square,
            on_activated: Box::new(clone!(
                #[weak]
                model,
                move |id| model.open_album(id)
            )),
            api_service: section_api_service.clone(),
        });
        let playlist_section = Rc::new(SearchSectionModel {
            store: ListStore::new(),
            shape: ImageShape::Square,
            on_activated: Box::new(clone!(
                #[weak]
                model,
                move |id| model.open_playlist(id)
            )),
            api_service: section_api_service.clone(),
        });

        let (track_header, track_card_list) = build_section(
            &all_box,
            &gettext("Tracks"),
            SearchType::Tracks,
            &track_section,
            &model,
            layout.get(),
            size.get(),
        );

        // Override track activation to pass the full Track.
        let track_section_clone = Rc::clone(&track_section);
        let model_weak = Rc::downgrade(&model);
        track_card_list
            .flowbox()
            .connect_child_activated(move |_, child| {
                let Some(card_widget) = child.child().and_then(|w| w.downcast::<CardWidget>().ok())
                else {
                    return;
                };
                let id = card_widget.card_id();
                if id.is_empty() {
                    return;
                }
                let Some(m) = model_weak.upgrade() else {
                    return;
                };
                if let Some(card_model) = track_section_clone.store.iter().find(|c| c.id() == id) {
                    if let Some(song) = card_model
                        .data()
                        .and_then(|d| d.downcast_ref::<Track>().cloned())
                    {
                        m.open_track(song);
                    }
                }
            });
        attach_track_card_menu(
            &all_box,
            &track_card_list,
            &track_section,
            model.app_model(),
            dispatcher.clone(),
        );

        let (artist_header, artist_card_list) = build_section(
            &all_box,
            &gettext("Artists"),
            SearchType::Artists,
            &artist_section,
            &model,
            layout.get(),
            size.get(),
        );

        let (album_header, album_card_list) = build_section(
            &all_box,
            &gettext("Albums"),
            SearchType::Albums,
            &album_section,
            &model,
            layout.get(),
            size.get(),
        );

        let (playlist_header, playlist_card_list) = build_section(
            &all_box,
            &gettext("Playlists"),
            SearchType::Playlists,
            &playlist_section,
            &model,
            layout.get(),
            size.get(),
        );

        // --- Scoped card view (artists / albums / playlists) ---
        let scope_cards_model = Rc::new(SearchScopeCardsModel::new(
            model.app_model(),
            dispatcher.clone(),
        ));
        let scope_card_list = Rc::new(CardList::new());
        scope_card_list.bind(&scope_cards_model, layout.get(), size.get());

        // --- Scoped track view (songs) ---
        let scope_tracks_model = Rc::new(SearchScopeTracksModel::new(
            model.app_model(),
            dispatcher.clone(),
        ));
        let track_listview =
            gtk::ListView::new(None::<gtk::NoSelection>, None::<gtk::ListItemFactory>);
        let scope_track_list =
            TrackList::new(track_listview.clone(), Rc::clone(&scope_tracks_model));

        // Constrain the track list width to match the Now Playing page.
        track_listview.set_hexpand(true);
        let tracks_clamp = libadwaita::Clamp::new();
        tracks_clamp.set_maximum_size(CLAMP_MAX_SIZE);
        tracks_clamp.set_tightening_threshold(CLAMP_MAX_SIZE);
        tracks_clamp.set_child(Some(&track_listview));

        // Constrain the combined view width to match the Now Playing / track views.
        all_box.set_hexpand(true);
        let all_clamp = libadwaita::Clamp::new();
        all_clamp.set_maximum_size(CLAMP_MAX_SIZE);
        all_clamp.set_tightening_threshold(CLAMP_MAX_SIZE);
        all_clamp.set_child(Some(&all_box));

        // --- Stack that swaps between the three presentations ---
        let content_stack = gtk::Stack::new();
        content_stack.set_vexpand(true);
        content_stack.add_named(&all_clamp, Some(PAGE_ALL));
        content_stack.add_named(scope_card_list.widget(), Some(PAGE_CARDS));
        content_stack.add_named(&tracks_clamp, Some(PAGE_TRACKS));
        content_stack.add_named(&build_empty_page(), Some(PAGE_EMPTY));
        content_stack.set_visible_child_name(PAGE_ALL);
        widget.imp().results_box.append(&content_stack);

        scope_track_list.connect_scrolling();

        // Card view menu (layout/size/sort controls) in the headerbar.
        let current_sort = Rc::new(Cell::new(SortOrder::RecentlyAdded));
        let view_menu = CardViewMenu::new(
            "search".to_string(),
            &[],
            Rc::clone(&layout),
            Rc::clone(&size),
            current_sort,
            &[],
            |_, _| {},
            Rc::clone(&track_card_list),
            dispatcher.clone(),
        );
        header.add_end(view_menu.widget());

        widget.connect_search_updated(clone!(
            #[weak]
            model,
            move |q| model.search(q)
        ));

        widget.connect_filter_selected(clone!(
            #[weak]
            model,
            move |filter| model.set_filter(filter)
        ));

        // Infinite scroll for the scoped views.
        widget.connect_edge_reached(clone!(
            #[weak]
            model,
            #[weak]
            scope_cards_model,
            #[weak]
            scope_tracks_model,
            move || match model.get_filter() {
                Some(SearchType::Tracks) => scope_tracks_model.load_more(),
                Some(_) => scope_cards_model.load_more(),
                None => {}
            }
        ));

        widget.set_active_filter(model.get_filter());

        Self {
            widget,
            model,
            track_section,
            artist_section,
            album_section,
            playlist_section,
            track_card_list,
            artist_card_list,
            album_card_list,
            playlist_card_list,
            section_headers: [track_header, artist_header, album_header, playlist_header],
            scope_cards_model,
            scope_tracks_model,
            scope_card_list,
            content_stack,
            view_menu,
            layout,
            size,
            debouncer: Debouncer::new(),
            children: vec![Box::new(scope_track_list)],
            header,
        }
    }

    fn section_card_lists(&self) -> [&Rc<CardList>; 4] {
        [
            &self.track_card_list,
            &self.artist_card_list,
            &self.album_card_list,
            &self.playlist_card_list,
        ]
    }

    /// Shows the sections that have results, without the grey placeholders
    /// of the others, or the empty page when none has any.
    fn show_sections(&self, has_results: [bool; 4]) {
        let sections = self.section_headers.iter().zip(self.section_card_lists());
        for ((header, list), has) in sections.zip(has_results) {
            list.remove_placeholders();
            header.set_visible(has);
            list.widget().set_visible(has);
        }
        if self.model.get_filter().is_none() {
            let any = has_results.iter().any(|has| *has);
            self.set_visible_page(if any { PAGE_ALL } else { PAGE_EMPTY });
        }
    }

    fn update_results(&self) {
        let Some(results) = self.model.get_results() else {
            return;
        };
        let has_results = [
            !results.tracks.items.is_empty(),
            !results.artists.items.is_empty(),
            !results.albums.items.is_empty(),
            !results.playlists.items.is_empty(),
        ];

        let tracks: Vec<CardModel> = results
            .tracks
            .items
            .iter()
            .map(|track| CardModel::from(track).with_data(track.clone()))
            .collect();
        replace_store_contents(&self.track_section.store, tracks);

        let artists: Vec<CardModel> = results.artists.items.iter().map(CardModel::from).collect();
        replace_store_contents(&self.artist_section.store, artists);

        let albums: Vec<CardModel> = results.albums.items.iter().map(CardModel::from).collect();
        replace_store_contents(&self.album_section.store, albums);

        let playlists: Vec<CardModel> = results
            .playlists
            .items
            .iter()
            .map(CardModel::from)
            .collect();
        replace_store_contents(&self.playlist_section.store, playlists);
        drop(results);

        self.show_sections(has_results);
    }

    /// Clear the combined-view sections and show skeleton placeholders.
    fn show_all_placeholders(&self) {
        for (header, list) in self.section_headers.iter().zip(self.section_card_lists()) {
            header.set_visible(true);
            list.widget().set_visible(true);
        }
        self.set_visible_page(PAGE_ALL);
        replace_store_contents(&self.track_section.store, Vec::new());
        replace_store_contents(&self.artist_section.store, Vec::new());
        replace_store_contents(&self.album_section.store, Vec::new());
        replace_store_contents(&self.playlist_section.store, Vec::new());
        self.track_card_list.show_placeholders();
        self.artist_card_list.show_placeholders();
        self.album_card_list.show_placeholders();
        self.playlist_card_list.show_placeholders();
    }

    /// Kick off a (debounced) search for the current query + filter, showing
    /// the appropriate loading state.
    fn trigger_search(&self) {
        match self.model.get_filter() {
            None => self.show_all_placeholders(),
            Some(SearchType::Tracks) => self.set_visible_page(PAGE_TRACKS),
            Some(_) => {
                self.set_visible_page(PAGE_CARDS);
                self.scope_card_list.show_placeholders();
            }
        }
        self.debouncer.debounce(
            SEARCH_DEBOUNCE_MS,
            clone!(
                #[weak(rename_to = model)]
                self.model,
                move || model.fetch_results()
            ),
        );
    }

    /// Switch the visible presentation and re-run the search for the new filter.
    fn on_filter_changed(&self) {
        let filter = self.model.get_filter();
        self.widget.set_active_filter(filter);

        // Hide the card style/size button on the tracks page since it's a list.
        self.view_menu
            .widget()
            .set_visible(!matches!(filter, Some(SearchType::Tracks)));

        match filter {
            None => self.set_visible_page(PAGE_ALL),
            Some(SearchType::Tracks) => self.set_visible_page(PAGE_TRACKS),
            Some(_) => {
                // Rebind so the correct image shape (round for artists) applies.
                self.scope_card_list.bind(
                    &self.scope_cards_model,
                    self.layout.get(),
                    self.size.get(),
                );
                self.set_visible_page(PAGE_CARDS);
            }
        }

        if self.model.has_query() {
            self.trigger_search();
        }
    }

    fn set_visible_page(&self, name: &str) {
        self.content_stack.set_visible_child_name(name);
    }

    fn on_scope_updated(&self) {
        match self.model.get_filter() {
            None => {}
            Some(SearchType::Tracks) => {
                let empty = self.scope_tracks_model.song_list_model().partial_len() == 0;
                self.set_visible_page(if empty { PAGE_EMPTY } else { PAGE_TRACKS });
            }
            Some(_) => {
                self.scope_card_list.remove_placeholders();
                let empty = !self.scope_cards_model.has_items();
                self.set_visible_page(if empty { PAGE_EMPTY } else { PAGE_CARDS });
            }
        }
    }
}

#[cfg(test)]
impl SearchResults {
    /// Types `query` in the search entry, as the user would.
    pub fn type_query_for_tests(&self, query: &str) {
        self.widget.imp().search_entry.set_text(query);
    }

    /// The combined view as a search in flight shows it: every section, with placeholders.
    pub fn show_loading_for_tests(&self) {
        self.show_all_placeholders();
    }

    /// The name of the page the results show, which of the four sections
    /// (tracks, artists, albums, playlists) are visible with their header,
    /// and how many of them still hold placeholders.
    pub fn shown_for_tests(&self) -> (String, [bool; 4], usize) {
        let page = self
            .content_stack
            .visible_child_name()
            .map(|name| name.to_string())
            .unwrap_or_default();
        let lists = self.section_card_lists();
        let mut visible = [false; 4];
        for (i, (header, list)) in self.section_headers.iter().zip(lists).enumerate() {
            visible[i] = header.is_visible() && list.widget().is_visible();
        }
        let placeholders = lists.iter().filter(|l| l.has_placeholders()).count();
        (page, visible, placeholders)
    }
}

impl Drop for SearchResults {
    fn drop(&mut self) {
        self.header.remove();
    }
}

impl Component for SearchResults {
    fn get_root_widget(&self) -> &gtk::Widget {
        self.widget.as_ref()
    }

    fn get_children(&mut self) -> Option<&mut Vec<Box<dyn EventListener>>> {
        Some(&mut self.children)
    }
}

impl EventListener for SearchResults {
    fn on_event(&mut self, app_event: &AppEvent) {
        match app_event {
            AppEvent::BrowserEvent(BrowserEvent::SearchUpdated) => {
                self.get_root_widget().grab_focus();
                self.trigger_search();
            }
            AppEvent::BrowserEvent(BrowserEvent::SearchFilterChanged) => {
                self.on_filter_changed();
            }
            AppEvent::BrowserEvent(BrowserEvent::SearchResultsUpdated) => {
                self.update_results();
            }
            AppEvent::BrowserEvent(BrowserEvent::SearchScopeUpdated(_)) => {
                self.on_scope_updated();
            }
            AppEvent::BrowserEvent(BrowserEvent::AlbumDetailsLoaded(id)) => {
                self.model.on_album_loaded(id);
            }
            AppEvent::BrowserEvent(
                BrowserEvent::CardLayoutChanged(_) | BrowserEvent::CardSizeChanged(_),
            ) => {
                let l = self.layout.get();
                let s = self.size.get();
                for cl in [
                    &self.track_card_list,
                    &self.artist_card_list,
                    &self.album_card_list,
                    &self.playlist_card_list,
                    &self.scope_card_list,
                ] {
                    cl.update_layout(l);
                    cl.update_size(s);
                }
                self.view_menu.sync(l);
            }
            _ => {}
        }
        self.broadcast_event(app_event);
    }
}
