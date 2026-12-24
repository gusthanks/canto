//! The search page: what it shows while a search runs and when it found nothing.

use super::*;

gtk_tests! {
    empty_search_says_so => assert_empty_search_says_so,
}

/// A search that found nothing shows "No Results Found" in place of four
/// section titles over grey cards, and a search that found only tracks
/// shows only that section. Renders "search-no-results" and
/// "search-tracks-only".
fn assert_empty_search_says_so() {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::Arc;

    use crate::app::components::{
        AppHeaderBar, CardLayout, CardSize, Component, EventListener, HeaderRegistrar,
        SearchResults, SearchResultsModel,
    };
    use crate::app::models::make_track;
    use crate::app::state::{AppState, BrowserAction};
    use crate::app::{AppModel, Dispatcher};

    force_dark();
    let token_provider: Arc<dyn canto_api::TokenProvider> = Arc::new(|| None::<String>);
    let api = Arc::new(canto_api::spotify_service(
        Arc::clone(&token_provider),
        token_provider,
        1024 * 1024,
        1024 * 1024,
    ));
    let app_model = Rc::new(AppModel::new(AppState::new(), api));
    let (sender, _receiver) = futures::channel::mpsc::unbounded();
    let dispatcher = Dispatcher::new(sender);
    // The search screen must exist in the state before its results arrive
    app_model.update_state(BrowserAction::Search("zzzzqqqq".to_string()).into());

    let header = HeaderRegistrar::new(AppHeaderBar::new(), Rc::new(RefCell::new(HashMap::new())))
        .page("search");
    let mut search = SearchResults::new(
        SearchResultsModel::new(Rc::clone(&app_model), dispatcher.clone()),
        Rc::new(Cell::new(CardLayout::Vertical)),
        Rc::new(Cell::new(CardSize::Medium)),
        dispatcher,
        header,
    );
    let window = gtk::Window::new();
    window.set_default_size(720, 640);
    window.set_child(Some(search.get_root_widget()));
    window.present();
    wait_mapped(search.get_root_widget(), 200);
    search.type_query_for_tests("zzzzqqqq");
    search.show_loading_for_tests();
    pump(200);
    let (page, visible, placeholders) = search.shown_for_tests();
    check(
        "a search in flight shows the four sections with placeholders",
        page == "all" && visible == [true; 4] && placeholders == 4,
        format!("page {page}, sections {visible:?}, {placeholders} with placeholders"),
    );

    let deliver = |search: &mut SearchResults, results: canto_api::models::SearchResults| {
        let events =
            app_model.update_state(BrowserAction::SetSearchResults(Box::new(results)).into());
        for event in &events {
            search.on_event(event);
        }
        pump(300);
    };

    deliver(&mut search, Default::default());
    let (page, _, placeholders) = search.shown_for_tests();
    check(
        "a search with no result shows the empty page, with no placeholder left",
        page == "empty" && placeholders == 0,
        format!("page {page}, {placeholders} sections with placeholders"),
    );
    let colors = distinct_colors(window.upcast_ref(), "search-no-results");
    check("the empty page draws its icon and text", colors > 3, colors);

    let mut only_tracks = canto_api::models::SearchResults::default();
    only_tracks.tracks.items = ["Found Song", "Another Found Song"]
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let mut track = make_track(&format!("found-{i}"));
            track.title = title.to_string();
            track
        })
        .collect();
    deliver(&mut search, only_tracks);
    let (page, visible, placeholders) = search.shown_for_tests();
    check(
        "a search that found only tracks shows only that section",
        page == "all" && visible == [true, false, false, false] && placeholders == 0,
        format!("page {page}, sections {visible:?}, {placeholders} with placeholders"),
    );
    distinct_colors(window.upcast_ref(), "search-tracks-only");

    search.show_loading_for_tests();
    pump(100);
    let (page, visible, _) = search.shown_for_tests();
    check(
        "the next search brings the four sections back",
        page == "all" && visible == [true; 4],
        format!("page {page}, sections {visible:?}"),
    );

    window.destroy();
    eprintln!("empty search ok");
}
