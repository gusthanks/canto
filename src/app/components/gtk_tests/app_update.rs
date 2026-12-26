//! The banner about a new version, under the top bar of the main window.
//!
//! This module's name puts it first in the run on purpose: on GTK 4.24 the
//! headless display server crashed when this check ran right after the lyrics
//! checks (doc/Pitfalls.md, section 8).

use super::*;

gtk_tests! {
    update_banner_follows_the_status => assert_update_banner_follows_the_status,
}

/// The banner about a new version, in the real window: hidden until an
/// update shows up, then its text, button and spinner follow the status; its
/// button runs `app.update`; it can be dismissed and comes back when the
/// status changes; and it fits a narrow window as well as a wide one.
/// Renders "update-banner-*".
fn assert_update_banner_follows_the_status() {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;

    use crate::app::components::{AppUpdate, EventListener, UpdateBanner};
    use crate::app::state::{AppState, UpdateStatus};
    use crate::app::{AppEvent, AppModel, Dispatcher};

    force_dark();
    no_animations();
    let builder = gtk::Builder::from_resource("/io/github/gusthanks/Canto/window.ui");
    let main: libadwaita::ApplicationWindow = builder.object("window").unwrap();
    // The application's action, which the test window has no application for
    let asked = Rc::new(Cell::new(0));
    let actions = gio::SimpleActionGroup::new();
    let update = gio::SimpleAction::new("update", None);
    update.connect_activate({
        let asked = Rc::clone(&asked);
        move |_, _| asked.set(asked.get() + 1)
    });
    actions.add_action(&update);
    main.insert_action_group("app", Some(&actions));

    let token_provider: Arc<dyn canto_api::TokenProvider> = Arc::new(|| None::<String>);
    let api = Arc::new(canto_api::spotify_service(
        Arc::clone(&token_provider),
        token_provider,
        1024 * 1024,
        1024 * 1024,
    ));
    let app_model = Rc::new(AppModel::new(AppState::new(), api));
    let (sender, _receiver) = futures::channel::mpsc::unbounded();
    let banner = UpdateBanner::from_builder(&builder);
    let mut updates = AppUpdate::new(
        banner.clone(),
        main.clone(),
        app_model,
        Dispatcher::new(sender),
    );
    let frame: gtk::Box = builder.object("update_banner").unwrap();

    check(
        "the banner starts hidden and its button is app.update",
        !banner.revealer.reveals_child()
            && banner.action.action_name().as_deref() == Some("app.update"),
        format!(
            "reveals={}, action={:?}",
            banner.revealer.reveals_child(),
            banner.action.action_name()
        ),
    );

    main.set_default_size(1024, 600);
    main.present();
    let mut show = |status: UpdateStatus, width: i32, tag: &str| {
        updates.on_event(&AppEvent::UpdateStatusChanged(status));
        main.set_default_size(width, 600);
        if status != UpdateStatus::UpToDate {
            wait_mapped(&frame, 300);
        }
        wait_frames(&main, 3);
        if status == UpdateStatus::UpToDate {
            return;
        }
        let bounds = frame.compute_bounds(&main);
        let fits = bounds
            .is_some_and(|b| b.width() > 0.0 && b.x() + b.width() <= main.width() as f32 + 0.5);
        check(
            &format!("the {status:?} banner fits inside a {width} px window"),
            fits,
            format!("window={}, bounds={:?}", main.width(), bounds),
        );
        distinct_colors(main.upcast_ref(), tag);
    };
    let parts = |banner: &UpdateBanner| {
        format!(
            "reveals={} text={:?} button={}:{:?} spinner={} icon={} dismiss={}",
            banner.revealer.reveals_child(),
            banner.label.label(),
            banner.action.is_visible(),
            banner.action.label(),
            banner.spinner.is_visible(),
            banner.icon.is_visible(),
            banner.dismiss.is_visible(),
        )
    };

    show(UpdateStatus::Available, 1024, "update-banner-available");
    check(
        "a new version shows the banner with \"Update and Restart\"",
        banner.revealer.reveals_child()
            && banner.label.label() == "A new version of Canto is available."
            && banner.action.is_mapped()
            && banner.action.label().as_deref() == Some("Update and Restart")
            && banner.action.is_sensitive()
            && banner.icon.is_visible()
            && !banner.spinner.is_visible()
            && banner.dismiss.is_visible(),
        parts(&banner),
    );
    banner.action.emit_clicked();
    pump(100);
    check(
        "the banner's button runs app.update",
        asked.get() == 1,
        asked.get(),
    );
    show(UpdateStatus::Available, 360, "update-banner-available-360");

    show(
        UpdateStatus::Installing,
        360,
        "update-banner-installing-360",
    );
    check(
        "while it installs: a spinner, no button and no way to dismiss",
        banner.revealer.reveals_child()
            && banner.label.label() == "Updating Canto…"
            && !banner.action.is_visible()
            && banner.spinner.is_visible()
            && !banner.icon.is_visible()
            && !banner.dismiss.is_visible(),
        parts(&banner),
    );

    show(UpdateStatus::Failed, 360, "update-banner-failed-360");
    check(
        "a failed update says where to update instead, with no button",
        banner.revealer.reveals_child()
            && banner.label.label().contains("flatpak update")
            && !banner.action.is_visible()
            && !banner.spinner.is_visible()
            && banner.dismiss.is_visible(),
        parts(&banner),
    );
    show(UpdateStatus::Failed, 1024, "update-banner-failed");

    banner.dismiss.emit_clicked();
    wait_frames(&main, 2);
    check(
        "the dismiss button hides the banner",
        !banner.revealer.reveals_child(),
        parts(&banner),
    );

    show(UpdateStatus::Installed, 1024, "update-banner-installed");
    check(
        "a version installed meanwhile brings the banner back with \"Restart\"",
        banner.revealer.reveals_child()
            && banner.label.label() == "A new version of Canto is installed. Restart to use it."
            && banner.action.is_mapped()
            && banner.action.label().as_deref() == Some("Restart")
            && !banner.spinner.is_visible()
            && banner.dismiss.is_visible(),
        parts(&banner),
    );

    show(UpdateStatus::UpToDate, 1024, "");
    check(
        "nothing to install hides the banner",
        !banner.revealer.reveals_child(),
        parts(&banner),
    );
    main.destroy();
}
