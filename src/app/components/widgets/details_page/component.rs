use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::header::DETAIL_SEPARATOR;
use super::{is_playback_event, DetailsHeader, DetailsPage, DetailsSectionWidget, PinnedPageModel};
use crate::app::components::{
    categories_in, filter_matches_nothing, labels, CardLayout, CardList, CardListModel, CardSize,
    Component, EmbeddedCardList, EventListener, FilterChips, HeaderBarModel, PageHeader, SortOrder,
    TrackList, TrackListModel, TrackSortOrder,
};
use crate::app::{AppEvent, Dispatcher};
use canto_config::feature_flags::{is_enabled, FeatureFlag};
use gettextrs::gettext;

const QUEUE: &str = "queue";

/// A generic details page component that wires all standard behavior
/// from a `PageModel` implementation automatically.
pub struct DetailsPageComponent<M> {
    model: Rc<M>,
    page: DetailsPage,
    content: gtk::Box,
    children: Vec<Box<dyn EventListener>>,
    header: PageHeader,
    // Header menu entries added by the page
    page_menu: Rc<RefCell<Vec<(String, String, Rc<dyn Fn()>)>>>,
    /// The filter buttons of its card lists, kept while the page lives
    filter_chips: Vec<Rc<FilterChips>>,
}

/// Sync the pin segment of the like+pin control from the model's current state.
fn set_pin_button_state<M: PinnedPageModel>(model: &M, header: &DetailsHeader) {
    let pin_enabled = is_enabled(FeatureFlag::PinnedObjects);
    header.set_pin_enabled(pin_enabled);
    let pin_visible = pin_enabled && model.is_liked();
    header.set_pin_visible(pin_visible);
    if pin_visible {
        header.set_pinned(model.is_pinned());
    }
}

impl<M: PinnedPageModel + 'static> DetailsPageComponent<M> {
    /// Create a details page with an internal content box.
    ///
    /// Use [`Self::create_track_list`] and [`Self::create_card_list`] to append
    /// widgets into the content area in call order.
    pub fn new<H: HeaderBarModel + 'static>(
        model: Rc<M>,
        headerbar_model: Rc<H>,
        header: PageHeader,
    ) -> Self {
        let page = DetailsPage::new(model.header_image_shape());
        let content = page.content().clone();

        header.set_title_revealed(false);
        header.set_floating(true);
        page.connect_title_reveal(clone!(
            #[strong]
            header,
            move |revealed| header.set_title_revealed(revealed)
        ));
        header.set_model(headerbar_model);

        let mut c = Self {
            model,
            page,
            content,
            children: vec![],
            header,
            page_menu: Default::default(),
            filter_chips: Vec::new(),
        };
        c.wire();
        c
    }

    /// Create a [`TrackList`] child, appending an optional label and a `ListView`
    /// to the content box. Registers the track list as an event listener.
    pub fn create_track_list(&mut self, label: Option<&str>) -> gtk::ListView
    where
        M: TrackListModel,
    {
        let listview = gtk::ListView::new(None::<gtk::NoSelection>, None::<gtk::ListItemFactory>);
        let section = DetailsSectionWidget::new(label, &listview);
        section.add_css_class("details-section--tracks");

        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        controls.set_valign(gtk::Align::Center);
        let filter_toggle = gtk::ToggleButton::builder()
            .icon_name("system-search-symbolic")
            // translators: Tooltip of the button that reveals the in-page track filter bar.
            .tooltip_text(gettext("Filter tracks (Ctrl+F)"))
            .focus_on_click(false)
            .valign(gtk::Align::Center)
            .build();
        filter_toggle.add_css_class("flat");
        filter_toggle.add_css_class("circular");
        filter_toggle.add_css_class("details-header__filter");

        // Sorting is one icon with a menu of the orders (the chosen one
        // marked), so the header's buttons fit on one line in a narrow
        // window; the icon takes the accent while the list is not in its
        // original order (Q34)
        let sort_menu = gio::Menu::new();
        for (label, target) in [
            // translators: Track sort option keeping album/playlist original track order.
            (gettext("Original Order"), "original"),
            // translators: Track sort option sorting alphabetically by track title.
            (gettext("Title"), "title"),
            // translators: Track sort option sorting alphabetically by artist name.
            (gettext("Artist"), "artist"),
            // translators: Track sort option sorting by track duration.
            (gettext("Duration"), "duration"),
        ] {
            sort_menu.append(Some(&label), Some(&format!("tracks.order::{target}")));
        }
        let sort_button = gtk::MenuButton::builder()
            .icon_name("canto-sort-symbolic")
            .menu_model(&sort_menu)
            // translators: Tooltip of the button sorting tracks in the current playlist, album, or Liked Songs page.
            .tooltip_text(gettext("Sort tracks"))
            .valign(gtk::Align::Center)
            .build();
        sort_button.add_css_class("flat");
        sort_button.add_css_class("circular");
        sort_button.add_css_class("details-section__sort");
        let sort_order = gio::SimpleAction::new_stateful(
            "order",
            Some(glib::VariantTy::STRING),
            &"original".to_variant(),
        );
        let sort_actions = gio::SimpleActionGroup::new();
        sort_actions.add_action(&sort_order);
        controls.insert_action_group("tracks", Some(&sort_actions));

        controls.append(&filter_toggle);
        controls.append(&sort_button);
        if label.is_some() {
            section.set_button(&controls);
        } else {
            self.page.header().set_track_controls(&controls);
        }

        let search_entry = gtk::SearchEntry::builder()
            // translators: Placeholder in the in-page filter bar for playlists, albums, and Liked Songs.
            .placeholder_text(gettext("Filter tracks…"))
            .hexpand(true)
            .build();
        search_entry.add_css_class("details-section__filter-entry");
        let filter_revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .reveal_child(false)
            .child(&search_entry)
            .build();
        section.set_filters(&filter_revealer);

        self.content.append(&section);

        let track_list = TrackList::new(listview.clone(), self.model.clone());
        // Requires an ancestor ScrolledWindow, provided by DetailsPage; must
        // run after the listview above is appended into the page's content.
        track_list.connect_scrolling();
        let controller = track_list.controller();

        filter_toggle.connect_toggled(clone!(
            #[weak]
            filter_revealer,
            #[weak]
            search_entry,
            move |toggle| {
                let active = toggle.is_active();
                filter_revealer.set_reveal_child(active);
                if active {
                    search_entry.grab_focus();
                    search_entry.select_region(0, -1);
                } else if !search_entry.text().is_empty() {
                    search_entry.set_text("");
                }
            }
        ));

        search_entry.connect_search_changed({
            let controller = controller.clone();
            move |entry| {
                controller.set_filter_query(&entry.text());
            }
        });
        search_entry.connect_stop_search(clone!(
            #[weak]
            filter_toggle,
            move |entry| {
                if !entry.text().is_empty() {
                    entry.set_text("");
                } else {
                    filter_toggle.set_active(false);
                }
            }
        ));

        sort_order.connect_change_state({
            let controller = controller.clone();
            let sort_button = sort_button.downgrade();
            move |action, value| {
                let Some(value) = value else { return };
                action.set_state(value);
                let order = match value.str() {
                    Some("title") => TrackSortOrder::Title,
                    Some("artist") => TrackSortOrder::Artist,
                    Some("duration") => TrackSortOrder::Duration,
                    _ => TrackSortOrder::Original,
                };
                if let Some(button) = sort_button.upgrade() {
                    if order == TrackSortOrder::Original {
                        button.remove_css_class("details-section__sort--active");
                    } else {
                        button.add_css_class("details-section__sort--active");
                    }
                }
                controller.set_sort_order(order);
            }
        });

        controller.connect_filter_state_changed(clone!(
            #[weak]
            section,
            #[weak]
            listview,
            move |filter_active, visible_count| {
                let empty = filter_active && visible_count == 0;
                section.set_empty(empty);
                listview.set_visible(!empty);
            }
        ));

        // Scoped Ctrl+F: intercepts while this page is the mapped page (and no
        // modal dialog is open) so global Ctrl+F Search keeps working elsewhere.
        let attached_key: Rc<
            RefCell<Option<(glib::WeakRef<gtk::Widget>, gtk::EventControllerKey)>>,
        > = Default::default();
        self.page.widget().connect_map({
            let attached = Rc::clone(&attached_key);
            let filter_toggle = filter_toggle.downgrade();
            let search_entry = search_entry.downgrade();
            move |page_widget| {
                if let Some((weak_root, prev)) = attached.borrow_mut().take() {
                    if let Some(root) = weak_root.upgrade() {
                        root.remove_controller(&prev);
                    }
                }
                let Some(root) = page_widget.root() else {
                    return;
                };
                let root_widget: gtk::Widget = root.upcast();
                let key_ctrl = gtk::EventControllerKey::new();
                key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);
                let filter_toggle = filter_toggle.clone();
                let search_entry = search_entry.clone();
                let weak_root = root_widget.downgrade();
                key_ctrl.connect_key_pressed(move |_, key, _, state| {
                    let mods = state
                        & (gtk::gdk::ModifierType::CONTROL_MASK
                            | gtk::gdk::ModifierType::ALT_MASK
                            | gtk::gdk::ModifierType::SUPER_MASK
                            | gtk::gdk::ModifierType::SHIFT_MASK);
                    if mods != gtk::gdk::ModifierType::CONTROL_MASK
                        || !matches!(key, gtk::gdk::Key::f | gtk::gdk::Key::F)
                    {
                        return glib::Propagation::Proceed;
                    }
                    let has_dialog = weak_root.upgrade().is_some_and(|w| {
                        w.downcast_ref::<libadwaita::ApplicationWindow>()
                            .and_then(|win| win.visible_dialog())
                            .is_some()
                            || w.downcast_ref::<libadwaita::Window>()
                                .and_then(|win| win.visible_dialog())
                                .is_some()
                    });
                    if has_dialog {
                        return glib::Propagation::Proceed;
                    }
                    if let Some(toggle) = filter_toggle.upgrade() {
                        toggle.set_active(true);
                    }
                    if let Some(entry) = search_entry.upgrade() {
                        entry.grab_focus();
                        entry.select_region(0, -1);
                    }
                    glib::Propagation::Stop
                });
                root_widget.add_controller(key_ctrl.clone());
                *attached.borrow_mut() = Some((root_widget.downgrade(), key_ctrl));
            }
        });
        self.page.widget().connect_unmap(move |_| {
            if let Some((weak_root, ctrl)) = attached_key.borrow_mut().take() {
                if let Some(root) = weak_root.upgrade() {
                    root.remove_controller(&ctrl);
                }
            }
        });

        self.children.push(Box::new(track_list));
        listview
    }

    /// Create an [`EmbeddedCardList`] with view controls, appending it to the content box
    /// and registering it as an event listener.
    ///
    /// The view button sits inline beside the label, and moves into the headerbar
    /// once the label row scrolls out of view. Returns the card grid.
    pub fn create_embedded_card_list(
        &mut self,
        label: Option<&str>,
        page_id: &str,
        available_sorts: &[SortOrder],
        shared_layout: Rc<Cell<CardLayout>>,
        shared_size: Rc<Cell<CardSize>>,
        dispatcher: Dispatcher,
    ) -> gtk::Widget
    where
        M: CardListModel,
    {
        let card_list = Rc::new(CardList::new());
        let grid = card_list.widget().clone();
        let section = DetailsSectionWidget::new(label, card_list.widget());
        self.content.append(&section);

        let on_filter_changed = clone!(
            #[weak]
            section,
            move |category: &str, visible_count: usize| {
                section.set_empty(filter_matches_nothing(category, visible_count));
            }
        );

        card_list.bind(&self.model, CardLayout::Vertical, CardSize::Large);
        card_list.show_placeholders();

        // The filters as buttons under the title (an artist's Albums,
        // Singles, EPs and Compilations), each shown while its kind is in
        // the list; the view menu keeps size and order (20/11)
        let filters = self.model.filter_options();
        if !filters.is_empty() {
            let chips = FilterChips::new(
                &filters,
                clone!(
                    #[strong]
                    card_list,
                    move |category: &str| {
                        card_list.set_filter(category);
                        on_filter_changed(category, card_list.visible_count());
                    }
                ),
            );
            section.set_filters(chips.widget());
            if let Some(store) = self.model.get_store() {
                let store = store.inner().clone();
                chips.show_categories(&categories_in(&store));
                let weak = Rc::downgrade(&chips);
                store.connect_items_changed(move |store, _, _, _| {
                    if let Some(chips) = weak.upgrade() {
                        chips.show_categories(&categories_in(store));
                    }
                });
            }
            self.filter_chips.push(chips);
        }

        let embedded = EmbeddedCardList::new(
            card_list,
            page_id,
            available_sorts,
            shared_layout,
            shared_size,
            &[],
            |_: &str, _: usize| {},
            {
                let model = Rc::downgrade(&self.model);
                move || model.upgrade().and_then(|m| m.playing_card())
            },
            dispatcher,
        );

        let button = embedded.view_button().clone();
        section.set_button(&button);
        let button_slot = section.button_slot().clone();

        // Weak, so the handler on the page's scroll adjustment doesn't keep
        // the button and its slots alive.
        self.page.connect_scrolled_past(
            section.header_row().upcast_ref(),
            clone!(
                #[weak]
                button,
                #[weak]
                button_slot,
                #[strong(rename_to = header)]
                self.header,
                move |past| {
                    if past {
                        // Keep the row's height once the button leaves it, so
                        // the content below doesn't shift.
                        button_slot.set_height_request(button_slot.height());
                        if button.parent().as_ref() == Some(button_slot.upcast_ref()) {
                            button_slot.remove(&button);
                        }
                        header.add_end(&button);
                    } else {
                        header.remove_end(&button);
                        if button.parent().is_none() {
                            button_slot.append(&button);
                        }
                    }
                }
            ),
        );

        self.children.push(Box::new(embedded));
        grid
    }

    pub fn page(&self) -> &DetailsPage {
        &self.page
    }

    pub fn model(&self) -> &Rc<M> {
        &self.model
    }

    /// For entries that need the page's widgets, like a dialog.
    pub fn add_menu_entry(&self, id: &str, label: &str, on_activate: impl Fn() + 'static) {
        self.page_menu
            .borrow_mut()
            .push((id.to_string(), label.to_string(), Rc::new(on_activate)));
        self.refresh_menu();
    }

    fn refresh_menu(&self) {
        let mut queue = vec![];
        if self.model.has_queue_menu() {
            queue.push((QUEUE.to_string(), labels::ADD_TO_QUEUE.clone()));
        }
        let mut other = self.model.header_menu_entries();
        other.extend(
            self.page_menu
                .borrow()
                .iter()
                .map(|(id, label, _)| (id.clone(), label.clone())),
        );
        let page_menu = Rc::downgrade(&self.page_menu);
        self.page.header().set_menu(
            &[queue, other],
            clone!(
                #[weak(rename_to = m)]
                self.model,
                move |id| {
                    let page_entry = page_menu.upgrade().and_then(|entries| {
                        entries
                            .borrow()
                            .iter()
                            .find(|(entry, _, _)| entry == id)
                            .map(|(_, _, f)| f.clone())
                    });
                    match (id, page_entry) {
                        (_, Some(on_activate)) => on_activate(),
                        (QUEUE, None) => m.queue_all(),
                        (other, None) => m.on_header_menu(other),
                    }
                }
            ),
        );
    }

    /// Wire up signal handlers and initial state based on the model's `PageModel` impl.
    /// Called once during construction.
    fn wire(&mut self) {
        if self.model.has_play_button() {
            self.page.header().connect_play(clone!(
                #[weak(rename_to = m)]
                self.model,
                move || m.toggle_play()
            ));
            self.page.header().connect_shuffle(clone!(
                #[weak(rename_to = m)]
                self.model,
                move || m.shuffle_play()
            ));
        }

        self.refresh_menu();

        if self.model.has_like_button() {
            self.page.header().connect_liked(clone!(
                #[weak(rename_to = m)]
                self.model,
                move || m.toggle_like()
            ));
            if self.model.supports_pin_button() {
                let (like, pin) = self.page.header().add_like_pin_segmented_button();
                like.connect_clicked(clone!(
                    #[weak(rename_to = m)]
                    self.model,
                    move |_| {
                        if m.is_liked() && m.is_pinned() {
                            m.toggle_pin();
                        }
                        m.toggle_like()
                    }
                ));
                pin.connect_clicked(clone!(
                    #[weak(rename_to = m)]
                    self.model,
                    move |_| m.toggle_pin()
                ));
            }
        }

        if self.model.has_share_button() {
            self.page.header().connect_share(clone!(
                #[weak(rename_to = m)]
                self.model,
                move || m.on_share_clicked()
            ));
        }

        self.page.connect_bottom_edge(clone!(
            #[weak(rename_to = m)]
            self.model,
            move || m.load_more()
        ));

        self.page.connect_retry(clone!(
            #[weak(rename_to = m)]
            self.model,
            move || m.retry_load()
        ));

        if self.model.supports_pin_button() {
            set_pin_button_state(&*self.model, self.page.header());
        }

        // Initial state
        if let Some(icon) = self.model.default_icon() {
            self.page.header().set_default_icon(icon);
        }
        if self.model.is_loaded() {
            self.refresh_details();
        } else {
            self.model.load_page_info();
        }
    }

    /// Refresh the page header from the model's current state.
    pub fn refresh_details(&self) {
        let detail = self.model.get_subtitle_detail();
        if let Some(title) = self.model.get_title() {
            let subtitle = self.model.get_subtitle().unwrap_or_default();
            let full_subtitle = match &detail {
                Some(detail) if !subtitle.is_empty() => {
                    format!("{subtitle}{DETAIL_SEPARATOR}{detail}")
                }
                Some(detail) => detail.clone(),
                None => subtitle.clone(),
            };
            self.page.set_details(&title, &full_subtitle);
            self.header.set_title(&title);
            self.header.set_subtitle(&subtitle);
        }

        // Set subtitle links if the model provides them
        let links = self.model.get_subtitle_links();
        if !links.is_empty() {
            let artists: Vec<(String, String)> = links
                .iter()
                .map(|a| (a.rri.id.clone(), a.name.clone()))
                .collect();
            self.page.header().set_subtitle_links(
                &artists,
                detail.as_deref(),
                clone!(
                    #[weak(rename_to = m)]
                    self.model,
                    move |id| {
                        m.navigate_to_subtitle_link(id);
                    }
                ),
            );
        }

        if let Some(caption) = self.model.get_caption() {
            self.page.header().set_caption(&caption);
            self.page.header().set_caption_visible(true);
            if let Some(tooltip) = self.model.caption_tooltip() {
                self.page.header().set_caption_link(
                    &tooltip,
                    clone!(
                        #[weak(rename_to = m)]
                        self.model,
                        move || m.on_caption_clicked()
                    ),
                );
            }
        }
        if self.model.has_like_button() {
            self.page.header().set_liked(self.model.is_liked());
            if !self.model.like_visible() {
                self.page.header().set_like_visible(false);
            }
            if let Some(tooltip) = self.model.like_tooltip(self.model.is_liked()) {
                self.page.header().set_like_tooltip(&tooltip);
            }
        }
        self.page
            .load_artwork_or_finish(self.model.get_artwork().as_ref(), self.model.api_service());
        if self.model.supports_pin_button() {
            set_pin_button_state(&*self.model, self.page.header());
        }
    }

    /// The page is being loaded again by its owner: drop "Couldn't Load".
    pub fn hide_load_failed(&self) {
        self.page.hide_load_failed();
    }

    /// The page widget, for what its screen tests read.
    #[cfg(test)]
    pub(crate) fn page_for_tests(&self) -> &DetailsPage {
        &self.page
    }

    /// Standard event handling. Returns true if the event was consumed.
    pub fn handle_event(&self, event: &AppEvent) -> bool {
        match event {
            AppEvent::BrowserEvent(crate::app::BrowserEvent::SongPlaybackRequested(id))
                if self.model.has_play_button() =>
            {
                self.model.start_play(id);
                return true;
            }
            AppEvent::BrowserEvent(crate::app::BrowserEvent::PageLoadFailed(page))
                if self.model.load_key().as_deref() == Some(page.as_str()) =>
            {
                self.page.show_load_failed();
                return true;
            }
            _ => (),
        }

        if self.model.should_refresh_details(event) {
            self.refresh_details();
            if self.model.has_play_button() {
                // Not when paused or stopped
                self.page
                    .header()
                    .set_playing(self.model.source_is_playing() && self.model.is_playing());
            }
            return true;
        }
        if self.model.should_refresh_liked(event) {
            if self.model.has_like_button() {
                self.page.header().set_liked(self.model.is_liked());
                if !self.model.like_visible() {
                    self.page.header().set_like_visible(false);
                }
                if let Some(tooltip) = self.model.like_tooltip(self.model.is_liked()) {
                    self.page.header().set_like_tooltip(&tooltip);
                }
                if self.model.supports_pin_button() {
                    set_pin_button_state(&*self.model, self.page.header());
                }
            }
            return true;
        }
        if matches!(
            event,
            AppEvent::BrowserEvent(crate::app::BrowserEvent::PinnedPlaylistsUpdated)
        ) {
            if self.model.supports_pin_button() {
                set_pin_button_state(&*self.model, self.page.header());
            }
            return true;
        }
        if let Some(playing) = is_playback_event(event) {
            if self.model.has_play_button() {
                self.page
                    .header()
                    .set_playing(self.model.source_is_playing() && playing);
            }
            return true;
        }
        false
    }
}

impl<M: PinnedPageModel + 'static> Component for DetailsPageComponent<M> {
    fn get_root_widget(&self) -> &gtk::Widget {
        self.page.widget().upcast_ref()
    }
    fn get_children(&mut self) -> Option<&mut Vec<Box<dyn EventListener>>> {
        Some(&mut self.children)
    }
}

impl<M> Drop for DetailsPageComponent<M> {
    fn drop(&mut self) {
        // Unregister from the shared header so a re-push re-registers cleanly.
        self.header.remove();
    }
}

impl<M: PinnedPageModel + 'static> EventListener for DetailsPageComponent<M> {
    fn on_event(&mut self, event: &AppEvent) {
        self.handle_event(event);
        self.broadcast_event(event);
    }
}

/// Generates the `Component` impl for a page struct that wraps `DetailsPageComponent`.
/// Expects the struct to have a field named `component`.
#[macro_export]
macro_rules! impl_details_component {
    ($ty:ty) => {
        impl Component for $ty {
            fn get_root_widget(&self) -> &gtk::Widget {
                self.component.get_root_widget()
            }
            fn get_children(&mut self) -> Option<&mut Vec<Box<dyn EventListener>>> {
                self.component.get_children()
            }
        }

        impl EventListener for $ty {
            fn on_event(&mut self, event: &AppEvent) {
                self.component.handle_event(event);
                self.broadcast_event(event);
            }
        }
    };
}
