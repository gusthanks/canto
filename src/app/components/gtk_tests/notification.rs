//! The notices at the bottom of the window (toasts).

use super::*;

gtk_tests! {
    removal_notice_offers_undo => assert_removal_notice_offers_undo,
}

/// The mapped button with this label under `root`, if any.
fn mapped_button(root: &gtk::Widget, label: &str) -> Option<gtk::Button> {
    let mut queue = std::collections::VecDeque::from([root.clone()]);
    while let Some(widget) = queue.pop_front() {
        if let Some(button) = widget.downcast_ref::<gtk::Button>() {
            if button.is_mapped() && button.label().as_deref() == Some(label) {
                return Some(button.clone());
            }
        }
        let mut child = widget.first_child();
        while let Some(widget) = child {
            child = widget.next_sibling();
            queue.push_back(widget);
        }
    }
    None
}

/// Removing something (a liked song, a track from a playlist) shows a notice
/// with an "Undo" button that puts it back, and a second removal replaces the
/// first notice, so the button on screen undoes the latest one. Renders
/// "undo-notice".
fn assert_removal_notice_offers_undo() {
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::app::components::{EventListener, Notification};
    use crate::app::models::make_track;
    use crate::app::state::Undo;
    use crate::app::AppEvent;

    force_dark();
    no_animations();
    let overlay = libadwaita::ToastOverlay::new();
    overlay.set_child(Some(&gtk::Label::new(Some("Liked Songs"))));
    let window = gtk::Window::new();
    window.set_default_size(560, 320);
    window.set_child(Some(&overlay));
    window.present();
    wait_mapped(&overlay, 200);

    let undone: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let mut notices = Notification::new(overlay.clone()).with_undo({
        let undone = Rc::clone(&undone);
        move |undo| {
            undone.borrow_mut().push(match undo {
                Undo::SaveTracks(tracks) => format!(
                    "like {}",
                    tracks
                        .iter()
                        .map(|track| track.rri.id.as_str())
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                Undo::AddTracksToPlaylist(playlist, tracks) => {
                    format!("add {} to {playlist}", tracks.len())
                }
            })
        }
    });
    let removed = |notices: &mut Notification, id: &str| {
        notices.on_event(&AppEvent::UndoShown(
            "Removed from Liked Songs".to_string(),
            Undo::SaveTracks(vec![make_track(id)]),
        ));
        pump(300);
    };

    removed(&mut notices, "first");
    let button = mapped_button(overlay.upcast_ref(), "Undo");
    check(
        "a removal shows a notice with an \"Undo\" button",
        button.is_some(),
        button.is_some(),
    );
    let colors = distinct_colors(window.upcast_ref(), "undo-notice");
    check("the notice draws its text and button", colors > 3, colors);

    // The same text again must not be swallowed as a repeat of the first
    removed(&mut notices, "second");
    if let Some(button) = mapped_button(overlay.upcast_ref(), "Undo") {
        button.emit_clicked();
    }
    pump(300);
    check(
        "after two removals the button puts back the latest one, once",
        *undone.borrow() == ["like second"],
        format!("{:?}", undone.borrow()),
    );
    let button = mapped_button(overlay.upcast_ref(), "Undo");
    check(
        "the notice leaves once its button is used",
        button.is_none(),
        button.is_some(),
    );

    window.destroy();
}
