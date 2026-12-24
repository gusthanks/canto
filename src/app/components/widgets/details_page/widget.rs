use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::CompositeTemplate;
use libadwaita::subclass::prelude::*;

use crate::app::components::display_add_css_provider;
use crate::app::components::utils::{decode_px, set_missing_art};
use crate::app::load;
use crate::app::models::ImageSet;
use canto_api::models::is_resource_url;

use super::{DetailsHeader, DetailsHeaderWidget, HeaderImageShape, HEADER_IMAGE_SIZE};

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/io/github/gusthanks/Canto/components/details_page.ui")]
    pub struct DetailsPageWidget {
        #[template_child]
        pub page_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub retry_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub scrolled_window: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub scroll_child: TemplateChild<gtk::Box>,
        #[template_child]
        pub header_area: TemplateChild<gtk::WindowHandle>,
        #[template_child]
        pub header: TemplateChild<DetailsHeaderWidget>,
        #[template_child]
        pub content: TemplateChild<gtk::Box>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DetailsPageWidget {
        const NAME: &'static str = "DetailsPageWidget";
        type Type = super::DetailsPageWidget;
        type ParentType = libadwaita::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for DetailsPageWidget {}
    impl WidgetImpl for DetailsPageWidget {}
    impl BinImpl for DetailsPageWidget {}
}

glib::wrapper! {
    pub struct DetailsPageWidget(ObjectSubclass<imp::DetailsPageWidget>)
        @extends gtk::Widget, libadwaita::Bin,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// `page_stack`'s pages (`details_page.blp`).
const PAGE: &str = "page";
const PAGE_FAILED: &str = "failed";

/// Gives the page's root the scrolling content's tint while the bar over it
/// is see-through (scrolled less than half the header), none after.
fn sync_edge_tint(
    root: &DetailsPageWidget,
    scroll_child: &gtk::Box,
    header_area: &impl IsA<gtk::Widget>,
    value: f64,
) {
    let (_, header_height, _, _) = header_area.measure(gtk::Orientation::Vertical, -1);
    let solid_bar = header_height > 0 && value >= header_height as f64 * 0.5;
    let tint = (!solid_bar)
        .then(|| super::tint::tint_of(scroll_child))
        .flatten();
    super::tint::set_tint(root, tint.as_deref());
}

/// A reusable details page layout used by album, artist, and playlist views:
/// the header (artwork, title, actions) above the content, scrolling together
/// (see `details_page.blp`).
///
/// The title is shown by the shared [`AppHeaderBar`](crate::app::components::AppHeaderBar),
/// revealed once the artwork scrolls away via [`Self::connect_title_reveal`].
pub struct DetailsPage {
    widget: DetailsPageWidget,
    header: DetailsHeader,
}

impl DetailsPage {
    fn load_css() {
        display_add_css_provider(resource!("/components/details_page/style.css"));
    }

    /// `shape` makes the header artwork square (albums) or circular (artists).
    pub fn new(shape: HeaderImageShape) -> Self {
        Self::load_css();
        let widget: DetailsPageWidget = glib::Object::new();
        let header = DetailsHeader::for_widget(widget.imp().header.get(), shape);
        let page = Self { widget, header };
        page.keep_top_edge_clean();
        page
    }

    /// The list starts 1 px under the card's top edge (`details_page.blp`):
    /// at a fractional scale that edge is a pixel row shared by the page bar
    /// and whatever is under it, and the songs scrolled up under the bar
    /// showed through it. The page itself fills that 1 px row: with the
    /// cover's tint while the bar is see-through, so the tint still reaches
    /// the edge, and with nothing once the bar turns solid (the title shows,
    /// as in [`Self::connect_title_reveal`]).
    fn keep_top_edge_clean(&self) {
        let imp = self.widget.imp();
        let adj = imp.scrolled_window.vadjustment();
        let root = self.widget.downgrade();
        let scroll_child = imp.scroll_child.downgrade();
        let header_area = imp.header_area.downgrade();
        adj.connect_value_changed(move |adj| {
            if let (Some(root), Some(scroll_child), Some(header_area)) = (
                root.upgrade(),
                scroll_child.upgrade(),
                header_area.upgrade(),
            ) {
                sync_edge_tint(&root, &scroll_child, &header_area, adj.value());
            }
        });
    }

    // Accessors

    pub fn widget(&self) -> &DetailsPageWidget {
        &self.widget
    }

    /// Where the page's sections go, top to bottom.
    pub fn content(&self) -> &gtk::Box {
        &self.widget.imp().content
    }

    pub fn header(&self) -> &DetailsHeader {
        &self.header
    }

    // Content updates

    /// Set title and subtitle on the header widget.
    pub fn set_details(&self, title: &str, subtitle: &str) {
        self.header.set_title(title);
        self.header.set_subtitle(subtitle);
    }

    /// Asynchronously load artwork from an ImageSet, or mark the page as loaded if none.
    pub fn load_artwork_or_finish(
        &self,
        art: Option<&ImageSet>,
        api_service: Arc<canto_api::ApiService>,
    ) {
        let url = art.and_then(|s| s.best_for_width(HEADER_IMAGE_SIZE as u32));
        if url.is_some_and(is_resource_url) {
            if let Some(header) = self.header.widget_weak().upgrade() {
                header.set_clickable_artwork(None);
                let imp = header.imp();
                imp.image.set_paintable(None::<&gdk::Paintable>);
                set_missing_art(&*imp.image_box, true);
                imp.image_box
                    .remove_css_class("details-header__image-placeholder");
            }
            self.set_loaded();
        } else if let Some(url) = url {
            let full_url = art.and_then(|s| s.largest()).unwrap_or(url).to_string();
            let url = url.to_string();
            let weak_header = self.header.widget_weak();
            let weak = self.widget.imp().scroll_child.downgrade();
            // Captured before spawning, so it describes the view that opened
            // this page.
            let tag = load::hero();
            let size = decode_px(HEADER_IMAGE_SIZE);
            glib::MainContext::default().spawn_local(async move {
                let texture = api_service.load_image(&url, size, size, tag).await;
                if let (Some(scroll_child), Some(ref texture)) = (weak.upgrade(), texture) {
                    let tint = crate::app::theme::extract_cover_accent_from_texture(texture);
                    super::tint::set_tint(&scroll_child, tint.as_deref());
                    if let Some(root) = scroll_child
                        .ancestor(DetailsPageWidget::static_type())
                        .and_downcast::<DetailsPageWidget>()
                    {
                        let imp = root.imp();
                        let value = imp.scrolled_window.vadjustment().value();
                        sync_edge_tint(&root, &scroll_child, &*imp.header_area, value);
                    }
                    if let Some(header) = weak_header.upgrade() {
                        let (title, subtitle, circular) = {
                            let imp = header.imp();
                            imp.image.set_paintable(Some(texture));
                            set_missing_art(&*imp.image_box, false);
                            imp.image_box
                                .remove_css_class("details-header__image-placeholder");
                            (
                                imp.title_label.label().to_string(),
                                header.subtitle_summary(),
                                imp.image_box
                                    .has_css_class("details-header__image--circular"),
                            )
                        };
                        header.set_clickable_artwork(Some(super::ArtworkViewerSource {
                            url,
                            full_url,
                            title,
                            subtitle,
                            tint,
                            circular,
                            preview: Some(texture.clone().upcast()),
                            api_service,
                        }));
                    }
                    scroll_child.add_css_class("details-page--loaded");
                }
            });
        } else {
            if let Some(header) = self.header.widget_weak().upgrade() {
                header.set_clickable_artwork(None);
            }
            self.set_loaded();
        }
    }

    /// Mark the page as loaded (triggers CSS transition out of skeleton/loading state).
    pub fn set_loaded(&self) {
        self.widget
            .imp()
            .scroll_child
            .add_css_class("details-page--loaded");
    }

    // A failed first load

    /// In place of placeholders that would never fill: says the page could
    /// not be loaded and offers "Try Again".
    pub fn show_load_failed(&self) {
        self.widget
            .imp()
            .page_stack
            .set_visible_child_name(PAGE_FAILED);
    }

    /// Back to the page itself (its placeholders, until the data arrives).
    pub fn hide_load_failed(&self) {
        self.widget.imp().page_stack.set_visible_child_name(PAGE);
    }

    /// "Try Again": shows the page again, then calls `f` to load it.
    pub fn connect_retry<F: Fn() + 'static>(&self, f: F) {
        let stack = self.widget.imp().page_stack.downgrade();
        self.widget.imp().retry_button.connect_clicked(move |_| {
            if let Some(stack) = stack.upgrade() {
                stack.set_visible_child_name(PAGE);
            }
            f()
        });
    }

    /// Whether the page shows its "Couldn't Load" state, and its button.
    #[cfg(test)]
    pub(crate) fn load_failed_for_tests(&self) -> (bool, gtk::Button) {
        let imp = self.widget.imp();
        (
            imp.page_stack.visible_child_name().as_deref() == Some(PAGE_FAILED),
            imp.retry_button.get(),
        )
    }

    // Scroll callbacks

    /// Connect a callback for when the user scrolls to the bottom (used for pagination).
    pub fn connect_bottom_edge<F: Fn() + 'static>(&self, f: F) {
        self.widget
            .imp()
            .scrolled_window
            .connect_edge_reached(move |_, pos| {
                if let gtk::PositionType::Bottom = pos {
                    f()
                }
            });
    }

    // Internal wiring

    /// Reveal `title` in the shared header once the artwork scrolls out of
    /// view, hiding it again at the top.
    ///
    /// Uses opacity, not `visible`: the shared header's `GtkStack` won't switch
    /// to a child whose `visible` is false, so it stays visible but transparent.
    pub fn connect_title_reveal<F: Fn(bool) + 'static>(&self, f: F) {
        let title_shown = Rc::new(Cell::new(false));
        let adj = self.widget.imp().scrolled_window.vadjustment();
        let header_area = self.widget.imp().header_area.get();

        adj.connect_value_changed(clone!(
            #[weak]
            header_area,
            move |adj| {
                let (_, header_height, _, _) = header_area.measure(gtk::Orientation::Vertical, -1);
                let header_height = header_height as f64;
                let scrolled_past = header_height > 0.0 && adj.value() >= header_height * 0.5;
                if scrolled_past != title_shown.get() {
                    title_shown.set(scrolled_past);
                    f(scrolled_past);
                }
            }
        ));
    }

    /// An album page filled like a real one (cover, caption, title, artist
    /// links, like and pin, share, menu), to look at how it lays out.
    #[cfg(test)]
    pub(crate) fn sample_for_tests(cover: &gdk::Paintable) -> Self {
        let page = Self::new(HeaderImageShape::Square);
        let header = page.header();
        header.connect_play(|| {});
        header.connect_shuffle(|| {});
        header.set_menu(&[vec![("queue".into(), "Add to Queue".into())]], |_| {});
        header.connect_liked(|| {});
        header.add_like_pin_segmented_button();
        header.connect_share(|| {});
        page.set_details("FLOWRA FM DISCO VOADOR", "");
        header.set_subtitle_links(
            &[
                ("1".into(), "Niink".into()),
                ("2".into(), "Supernova Ent".into()),
            ],
            Some("2026 · 12 songs"),
            |_| {},
        );
        header.set_caption("Album");
        header.set_liked(true);
        header.set_pin_enabled(true);
        header.set_pin_visible(true);
        header.set_pinned(false);
        if let Some(widget) = header.widget_weak().upgrade() {
            let imp = widget.imp();
            imp.image.set_paintable(Some(cover));
            set_missing_art(&*imp.image_box, false);
            imp.image_box
                .remove_css_class("details-header__image-placeholder");
        }
        super::tint::set_tint(&*page.widget.imp().scroll_child, Some("#b0281e"));
        page.set_loaded();
        page
    }

    /// Adds the album's track list, with its first `count` tracks (up to
    /// four), under the header.
    #[cfg(test)]
    pub(crate) fn add_sample_tracks_for_tests(&self, count: u32) {
        self.content().append(&sample_tracks_for_tests(count));
    }

    /// The parts of the page that its layout checks read.
    #[cfg(test)]
    pub(crate) fn parts_for_tests(&self) -> PagePartsForTests {
        let page = self.widget.imp();
        let header = page.header.get();
        let imp = header.imp();
        PagePartsForTests {
            scrolled_window: page.scrolled_window.get(),
            scroll_child: page.scroll_child.get(),
            breakpoint_bin: imp.breakpoint_bin.get(),
            header_box: imp.header_box.get(),
            image_box: imp.image_box.get(),
            title: imp.title_label.get(),
            buttons: imp.button_box.get(),
            menu: imp.menu_button.get(),
            header,
        }
    }

    pub fn connect_scrolled_past<F: Fn(bool) + 'static>(&self, widget: &gtk::Widget, f: F) {
        let past = Rc::new(Cell::new(false));
        let scroll_child = self.widget.imp().scroll_child.get();
        let update = Rc::new(clone!(
            #[weak]
            widget,
            #[weak]
            scroll_child,
            move |adj: &gtk::Adjustment| {
                if widget.height() == 0 {
                    return;
                }
                let bottom = gtk::graphene::Point::new(0.0, widget.height() as f32);
                let Some(point) = widget.compute_point(&scroll_child, &bottom) else {
                    return;
                };
                let scrolled_past = adj.value() >= point.y() as f64;
                if scrolled_past != past.get() {
                    past.set(scrolled_past);
                    f(scrolled_past);
                }
            }
        ));

        let adj = self.widget.imp().scrolled_window.vadjustment();
        let on_value = Rc::clone(&update);
        adj.connect_value_changed(move |adj| on_value(adj));
        adj.connect_changed(move |adj| {
            let update = Rc::clone(&update);
            let adj = adj.clone();
            glib::idle_add_local_once(move || update(&adj));
        });
    }
}

/// The parts of a details page that its layout checks read.
#[cfg(test)]
pub(crate) struct PagePartsForTests {
    pub scrolled_window: gtk::ScrolledWindow,
    /// What scrolls: the header above the content
    pub scroll_child: gtk::Box,
    pub header: DetailsHeaderWidget,
    pub breakpoint_bin: libadwaita::BreakpointBin,
    /// The header's layout: the cover beside the text, or above it
    pub header_box: gtk::Box,
    pub image_box: gtk::Box,
    pub title: gtk::Label,
    pub buttons: gtk::Box,
    pub menu: gtk::MenuButton,
}

/// An album's track list, as `DetailsPageComponent::create_track_list` and
/// `TrackList` set it up, with its first `count` rows (one to four) filled
/// like an album's.
#[cfg(test)]
fn sample_tracks_for_tests(count: u32) -> super::DetailsSectionWidget {
    use crate::app::components::TrackRow;
    let all = ["Intro", "Disco Voador", "Flowra FM", "Saideira"];
    let count = count.clamp(1, all.len() as u32);
    let titles = gtk::StringList::new(&all[..count as usize]);
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        item.downcast_ref::<gtk::ListItem>()
            .unwrap()
            .set_selectable(false);
    });
    factory.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let title = item
            .item()
            .and_downcast::<gtk::StringObject>()
            .map(|s| s.string().to_string())
            .unwrap_or_default();
        let row = TrackRow::new();
        // One card, rounded at both ends, as an album's single disc
        row.set_disc_position(item.position() == 0, item.position() + 1 == count);
        row.fill_for_tests(
            item.position() + 1,
            &title,
            &["Niink", "Supernova Ent"],
            "3∶12",
            item.position() == 1,
        );
        item.set_child(Some(&row));
    });
    let list = gtk::ListView::new(Some(gtk::NoSelection::new(Some(titles))), Some(factory));
    list.add_css_class("playlist");
    list.add_css_class("playlist--single-card");
    list.set_show_separators(false);
    list.set_valign(gtk::Align::Start);
    list.set_single_click_activate(true);
    let section = super::DetailsSectionWidget::new(None, &list);
    section.add_css_class("details-section--tracks");
    section
}
