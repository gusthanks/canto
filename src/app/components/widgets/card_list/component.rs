use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

use super::card_view_menu::{effective_sort, CardViewMenu};
use super::page_widget::CardListWidget;
use super::traits::CardListPageModel;
use super::widget::{changes_playing_card, CardList, PlayingCard};
use crate::app::components::navigation_panel::{build_context_menu, NavigationPanelModel};
use crate::app::components::{labels, CardLayout, CardSize, Component, EventListener, SortOrder};
use crate::app::models::FilterOption;
use crate::app::state::LoginEvent;
use crate::app::{AppEvent, BrowserEvent, Dispatcher};
use crate::settings::StateTracker;

// Constants

/// Margin (in pixels) around the card list inside the scrolled window.
const CARD_LIST_MARGIN: i32 = 12;

pub fn filter_matches_nothing(category: &str, visible_count: usize) -> bool {
    !category.is_empty() && visible_count == 0
}

fn update_status<M: CardListPageModel>(
    status_page: &libadwaita::StatusPage,
    model: &M,
    card_list: &CardList,
) {
    let loading = card_list.has_placeholders() || (card_list.is_filtered() && model.has_more());
    let filter_empty =
        model.has_items() && card_list.is_filtered() && card_list.visible_count() == 0;
    status_page.set_title(&if filter_empty {
        labels::NO_FILTER_RESULTS.clone()
    } else {
        model.empty_title()
    });
    status_page.set_visible(!loading && (filter_empty || !model.has_items()));
}

/// The status page as the model's empty state (its usual texts).
fn set_empty_state<M: CardListPageModel>(
    status_page: &libadwaita::StatusPage,
    retry_button: &gtk::Button,
    model: &M,
) {
    status_page.set_title(&model.empty_title());
    status_page.set_description(Some(&model.empty_description()));
    status_page.set_icon_name(Some(model.empty_icon()));
    retry_button.set_visible(false);
}

/// The status page as "Couldn't Load This Page", with its "Try Again".
fn set_failed_state(status_page: &libadwaita::StatusPage, retry_button: &gtk::Button) {
    status_page.set_title(&labels::PAGE_LOAD_FAILED);
    status_page.set_description(Some(&labels::PAGE_LOAD_FAILED_HINT));
    status_page.set_icon_name(Some("dialog-warning-symbolic"));
    retry_button.set_visible(true);
    status_page.set_visible(true);
}

/// A filter or the "Random" sort needs every page: a filter to find what it
/// keeps, a shuffle to mix the whole library, not only what has loaded.
fn load_more_for_filter<M: CardListPageModel>(model: &M, card_list: &CardList) {
    let needs_all = card_list.is_filtered() || card_list.sort() == SortOrder::Random;
    if needs_all && model.has_more() {
        card_list.append_placeholders();
        model.load_more();
    }
}

/// A unified card list component that handles events and wiring automatically.
///
/// Owns the `CardListWidget` (template-based), `CardList`, `CardViewMenu`,
/// and handles `CardLayoutChanged`/`CardSizeChanged` events internally.
pub struct CardListComponent<M: CardListPageModel + 'static> {
    model: Rc<M>,
    page_widget: CardListWidget,
    card_list: Rc<CardList>,
    view_menu: CardViewMenu,
    layout: Rc<Cell<CardLayout>>,
    size: Rc<Cell<CardSize>>,
    current_sort: Rc<Cell<SortOrder>>,
    /// The first load failed: the status page offers "Try Again".
    load_failed: Rc<Cell<bool>>,
    retry_button: gtk::Button,
}

impl<M: CardListPageModel + 'static> CardListComponent<M> {
    pub fn new(
        model: Rc<M>,
        layout: Rc<Cell<CardLayout>>,
        size: Rc<Cell<CardSize>>,
        dispatcher: Dispatcher,
    ) -> Self {
        let page_widget = CardListWidget::new();

        let card_list = Rc::new(CardList::new());
        card_list.widget().set_margin_start(CARD_LIST_MARGIN);
        card_list.widget().set_margin_end(CARD_LIST_MARGIN);
        card_list.widget().set_margin_top(CARD_LIST_MARGIN);
        card_list.widget().set_margin_bottom(CARD_LIST_MARGIN);

        // Wire card list into template overlay
        page_widget.overlay().set_child(Some(card_list.widget()));

        // Configure status page from model. Its button shows only after a
        // failed first load (set_failed_state).
        let status_page = page_widget.status_page();
        let retry_button = gtk::Button::builder()
            .label(labels::TRY_AGAIN.as_str())
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        status_page.set_child(Some(&retry_button));
        set_empty_state(status_page, &retry_button, &*model);
        status_page.set_visible(false);
        let load_failed = Rc::new(Cell::new(false));

        // Infinite scroll
        let card_list_weak = Rc::downgrade(&card_list);
        page_widget.scrolled_window().connect_edge_reached(clone!(
            #[weak]
            model,
            move |_, pos| {
                if pos == gtk::PositionType::Bottom && model.has_more() {
                    if let Some(cl) = card_list_weak.upgrade() {
                        cl.append_placeholders();
                    }
                    model.load_more();
                }
            }
        ));

        card_list.bind(&model, layout.get(), size.get());
        card_list.set_playing(model.playing_card());
        card_list.show_placeholders();

        // "Try Again": back to the placeholders, and the first read again
        retry_button.connect_clicked({
            let status_page = status_page.clone();
            let model = Rc::downgrade(&model);
            let card_list = Rc::downgrade(&card_list);
            let load_failed = Rc::clone(&load_failed);
            move |retry_button| {
                if let (Some(model), Some(card_list)) = (model.upgrade(), card_list.upgrade()) {
                    load_failed.set(false);
                    set_empty_state(&status_page, retry_button, &*model);
                    status_page.set_visible(false);
                    card_list.show_placeholders();
                    model.refresh();
                }
            }
        });

        let page_id = model.page_id().to_string();
        let tracker = StateTracker::new_from_gsettings();
        let preferred_sort = tracker.load_sort_order(&page_id);
        let current_sort = effective_sort(preferred_sort, model.available_sort_orders());
        let current_sort = Rc::new(Cell::new(current_sort));

        if current_sort.get() != SortOrder::RecentlyAdded {
            card_list.set_sort(current_sort.get());
        }

        let on_filter_changed = {
            let status_page = page_widget.status_page().clone();
            let model = Rc::downgrade(&model);
            let card_list = Rc::downgrade(&card_list);
            let load_failed = Rc::clone(&load_failed);
            move |category: &str, _: usize| {
                if let (Some(model), Some(card_list)) = (model.upgrade(), card_list.upgrade()) {
                    if let Some(filter) = model.resolve_filter(category) {
                        card_list.set_card_filter(filter);
                    }
                    load_more_for_filter(&*model, &card_list);
                    if !load_failed.get() {
                        update_status(&status_page, &*model, &card_list);
                    }
                }
            }
        };

        let view_menu = CardViewMenu::new(
            page_id,
            model.available_sort_orders(),
            Rc::clone(&layout),
            Rc::clone(&size),
            Rc::clone(&current_sort),
            &model.filter_options(),
            on_filter_changed,
            Rc::clone(&card_list),
            dispatcher,
        );

        Self {
            model,
            page_widget,
            card_list,
            view_menu,
            layout,
            size,
            current_sort,
            load_failed,
            retry_button,
        }
    }

    /// The page is loading again, or has loaded: drop "Couldn't Load".
    fn clear_load_failed(&self) {
        if self.load_failed.replace(false) {
            set_empty_state(
                self.page_widget.status_page(),
                &self.retry_button,
                &*self.model,
            );
            self.page_widget.status_page().set_visible(false);
        }
    }

    /// Whether the status page shows, its title, its "Try Again" button and
    /// whether the list shows placeholders.
    #[cfg(test)]
    pub(crate) fn status_for_tests(&self) -> (bool, String, gtk::Button, bool) {
        let status_page = self.page_widget.status_page();
        (
            status_page.is_visible(),
            status_page.title().to_string(),
            self.retry_button.clone(),
            self.card_list.has_placeholders(),
        )
    }

    pub fn view_button(&self) -> &libadwaita::SplitButton {
        self.view_menu.widget()
    }

    pub fn shuffle_button(&self) -> &gtk::Button {
        self.view_menu.shuffle_button()
    }

    /// Right click on a card opens the same menu as its row in Your Library
    pub fn set_card_menu(&self, nav: Rc<NavigationPanelModel>) {
        let model = Rc::downgrade(&self.model);
        self.card_list.set_context_menu(move |card| {
            let destination = model.upgrade()?.card_destination(card)?;
            build_context_menu(&destination, &nav)
        });
    }
}

impl<M: CardListPageModel + 'static> EventListener for CardListComponent<M> {
    fn on_event(&mut self, event: &AppEvent) {
        match event {
            AppEvent::BrowserEvent(BrowserEvent::SortOrderChanged(page, SortOrder::Random))
                if page.as_str() == self.model.page_id() =>
            {
                load_more_for_filter(&*self.model, &self.card_list);
            }
            AppEvent::LoginEvent(LoginEvent::LoginCompleted) => {
                self.clear_load_failed();
                self.card_list.show_placeholders();
                self.model.refresh();
            }
            // The first read failed: say so, in place of placeholders that
            // would never fill. A list that already shows cards keeps them.
            AppEvent::BrowserEvent(BrowserEvent::PageLoadFailed(page))
                if *page == self.model.load_key() && !self.model.has_items() =>
            {
                self.card_list.remove_placeholders();
                self.load_failed.set(true);
                set_failed_state(self.page_widget.status_page(), &self.retry_button);
            }
            AppEvent::BrowserEvent(
                BrowserEvent::CardLayoutChanged(_) | BrowserEvent::CardSizeChanged(_),
            ) => {
                self.card_list.update_layout(self.layout.get());
                self.card_list.update_size(self.size.get());
                self.view_menu.sync(self.layout.get());
            }
            _ => {}
        }

        if changes_playing_card(event) {
            self.card_list.set_playing(self.model.playing_card());
        }

        if self.model.should_refresh(event) {
            self.clear_load_failed();
            self.card_list.remove_placeholders();
            if self.model.has_items() {
                let adj = self.page_widget.scrolled_window().vadjustment();
                if adj.upper() <= adj.page_size() && self.model.has_more() {
                    self.card_list.append_placeholders();
                    self.model.load_more();
                }
                load_more_for_filter(&*self.model, &self.card_list);
                let sort = self.current_sort.get();
                if sort != SortOrder::RecentlyAdded {
                    self.card_list.set_sort(sort);
                }
            }
            update_status(
                self.page_widget.status_page(),
                &*self.model,
                &self.card_list,
            );
        }
    }
}

impl<M: CardListPageModel + 'static> Component for CardListComponent<M> {
    fn get_root_widget(&self) -> &gtk::Widget {
        self.page_widget.as_ref()
    }
}

/// A lightweight card list handler for embedding inside a `DetailsPageComponent`.
///
/// Unlike `CardListComponent`, this does NOT own a scrolled window or status page
/// (the parent detail page provides those). It only manages the `CardList` +
/// `CardViewMenu` + style event handling. Sort is handled locally by the menu.
pub struct EmbeddedCardList {
    card_list: Rc<CardList>,
    playing_card: Box<dyn Fn() -> PlayingCard>,
    view_menu: CardViewMenu,
    layout: Rc<Cell<CardLayout>>,
    size: Rc<Cell<CardSize>>,
}

impl EmbeddedCardList {
    pub fn new(
        card_list: Rc<CardList>,
        page_id: &str,
        available_sorts: &[SortOrder],
        layout: Rc<Cell<CardLayout>>,
        size: Rc<Cell<CardSize>>,
        filters: &[FilterOption],
        on_filter_changed: impl Fn(&str, usize) + 'static,
        playing_card: impl Fn() -> PlayingCard + 'static,
        dispatcher: Dispatcher,
    ) -> Self {
        // Apply shared style/size (card list may have been created with defaults)
        card_list.update_layout(layout.get());
        card_list.update_size(size.get());
        card_list.set_playing(playing_card());

        let tracker = StateTracker::new_from_gsettings();
        let preferred_sort = tracker.load_sort_order(page_id);
        let current_sort = Rc::new(Cell::new(effective_sort(preferred_sort, available_sorts)));

        // Apply initial sort if not default
        if current_sort.get() != SortOrder::RecentlyAdded {
            card_list.set_sort(current_sort.get());
        }

        let view_menu = CardViewMenu::new(
            page_id.to_string(),
            available_sorts,
            Rc::clone(&layout),
            Rc::clone(&size),
            current_sort,
            filters,
            on_filter_changed,
            Rc::clone(&card_list),
            dispatcher,
        );

        Self {
            card_list,
            playing_card: Box::new(playing_card),
            view_menu,
            layout,
            size,
        }
    }

    pub fn view_button(&self) -> &libadwaita::SplitButton {
        self.view_menu.widget()
    }
}

impl EventListener for EmbeddedCardList {
    fn on_event(&mut self, event: &AppEvent) {
        if let AppEvent::BrowserEvent(
            BrowserEvent::CardLayoutChanged(_) | BrowserEvent::CardSizeChanged(_),
        ) = event
        {
            self.card_list.update_layout(self.layout.get());
            self.card_list.update_size(self.size.get());
            self.view_menu.sync(self.layout.get());
        }
        if changes_playing_card(event) {
            self.card_list.set_playing((self.playing_card)());
        }
    }
}
