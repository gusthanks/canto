use crate::app::components::EventListener;
use crate::app::state::{PlaybackEvent, Undo};
use crate::app::AppEvent;
use gettextrs::*;
use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

const CONNECTION_LOST_KEY: &str = "connection-lost";
const RESTART_REQUIRED_KEY: &str = "restart-required";

type ActiveToasts = Rc<RefCell<HashMap<String, libadwaita::Toast>>>;

#[derive(Clone)]
pub struct Notification {
    toast_overlay: libadwaita::ToastOverlay,
    active: ActiveToasts,
    /// What an "Undo" button runs (`with_undo`).
    undo: Option<Rc<dyn Fn(Undo)>>,
    /// The undo notice on screen, if any: a newer one takes its place.
    last_undo: Rc<RefCell<Option<libadwaita::Toast>>>,
    undo_count: Rc<Cell<u32>>,
}

impl Notification {
    pub fn new(toast_overlay: libadwaita::ToastOverlay) -> Self {
        let notification = Self {
            toast_overlay,
            active: Rc::new(RefCell::new(HashMap::new())),
            undo: None,
            last_undo: Rc::new(RefCell::new(None)),
            undo_count: Rc::new(Cell::new(0)),
        };
        if let Some(window) = notification.window() {
            let notification = notification.clone();
            window.connect_visible_dialog_notify(move |_| notification.dialog_changed());
        }
        notification
    }

    /// `run` puts back what an undo notice's button stands for.
    pub fn with_undo(mut self, run: impl Fn(Undo) + 'static) -> Self {
        self.undo = Some(Rc::new(run));
        self
    }

    fn window(&self) -> Option<libadwaita::ApplicationWindow> {
        self.toast_overlay.root()?.downcast().ok()
    }

    fn current_overlay(&self) -> (libadwaita::ToastOverlay, Option<libadwaita::Dialog>) {
        self.window()
            .and_then(|window| window.visible_dialog())
            .and_then(|dialog| Some((find_toast_overlay(dialog.upcast_ref())?, Some(dialog))))
            .unwrap_or_else(|| (self.toast_overlay.clone(), None))
    }

    fn dialog_changed(&self) {
        let connection_lost = self.active.borrow().contains_key(CONNECTION_LOST_KEY);
        if connection_lost {
            self.set_connection_lost(false);
            self.set_connection_lost(true);
        }
    }

    fn add(&self, key: String, toast: libadwaita::Toast) {
        if self.active.borrow().contains_key(&key) {
            return;
        }

        let active = self.active.clone();
        let dismiss_key = key.clone();
        toast.connect_dismissed(move |_| {
            active.borrow_mut().remove(&dismiss_key);
        });

        let (overlay, dialog) = self.current_overlay();
        if let Some(dialog) = dialog.filter(|_| key != CONNECTION_LOST_KEY) {
            let toast = toast.clone();
            dialog.connect_closed(move |_| toast.dismiss());
        }
        self.active.borrow_mut().insert(key, toast.clone());
        overlay.add_toast(toast);
    }

    fn dismiss(&self, key: &str) {
        let toast = self.active.borrow().get(key).cloned();
        if let Some(toast) = toast {
            toast.dismiss();
        }
    }

    fn show(&self, content: &str) {
        let toast = libadwaita::Toast::builder()
            .title(content)
            .timeout(4)
            .build();
        // Dedup identical messages by their text.
        self.add(content.to_string(), toast);
    }

    /// A notice with an "Undo" button, for something just removed. One at a
    /// time: a second removal replaces the first notice instead of waiting
    /// behind it, so the button on screen always undoes the latest one.
    fn show_undo(&self, content: &str, undo: Undo) {
        let previous = self.last_undo.borrow_mut().take();
        if let Some(previous) = previous {
            previous.dismiss();
        }
        let toast = libadwaita::Toast::builder()
            .title(content)
            // translators: Button in a notification shown after removing something (a liked song, a track from a playlist): it puts it back.
            .button_label(gettext("Undo"))
            .build();
        let run = self.undo.clone();
        toast.connect_button_clicked(move |_| {
            if let Some(run) = &run {
                run(undo.clone());
            }
        });
        self.last_undo.replace(Some(toast.clone()));
        self.undo_count.set(self.undo_count.get().wrapping_add(1));
        self.add(format!("undo-{}", self.undo_count.get()), toast);
    }

    fn show_restart_required(&self) {
        let toast = libadwaita::Toast::builder()
            // translators: Shown in a toast after closing settings when a changed setting needs an app restart.
            .title(gettext("Please restart the app to apply the changes"))
            // translators: Button in the toast that restarts the app to apply changed settings.
            .button_label(gettext("Restart"))
            .action_name("app.restart")
            .build();
        self.add(RESTART_REQUIRED_KEY.to_string(), toast);
    }

    fn set_connection_lost(&self, lost: bool) {
        if lost {
            let content = gtk::Box::builder().spacing(8).build();
            let spinner = libadwaita::Spinner::builder()
                .width_request(18)
                .height_request(18)
                .valign(gtk::Align::Center)
                .build();
            // translators: Shown in a toast while the app has lost its network connection and is retrying.
            let label = gtk::Label::builder()
                .label(gettext("Connection lost. Trying to reconnect…"))
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            content.append(&spinner);
            content.append(&label);

            let toast = libadwaita::Toast::builder()
                .custom_title(&content)
                .timeout(0)
                .priority(libadwaita::ToastPriority::High)
                .build();
            self.add(CONNECTION_LOST_KEY.to_string(), toast);
        } else {
            self.dismiss(CONNECTION_LOST_KEY);
        }
    }
}

impl EventListener for Notification {
    fn on_event(&mut self, event: &AppEvent) {
        match event {
            AppEvent::NotificationShown(content) => self.show(content),
            AppEvent::UndoShown(content, undo) => self.show_undo(content, undo.clone()),
            AppEvent::RestartRequiredShown => self.show_restart_required(),
            AppEvent::ConnectionLostChanged(lost) => self.set_connection_lost(*lost),
            AppEvent::PlaybackEvent(PlaybackEvent::NoPreviousTrack) => {
                // translators: Shown in a toast when the user presses Previous but there is no earlier track to play.
                self.show(&gettext("No previous track"))
            }
            _ => {}
        }
    }
}

fn find_toast_overlay(root: &gtk::Widget) -> Option<libadwaita::ToastOverlay> {
    let mut queue = std::collections::VecDeque::from([root.clone()]);
    while let Some(widget) = queue.pop_front() {
        if let Some(overlay) = widget.downcast_ref::<libadwaita::ToastOverlay>() {
            return Some(overlay.clone());
        }
        let mut child = widget.first_child();
        while let Some(widget) = child {
            child = widget.next_sibling();
            queue.push_back(widget);
        }
    }
    None
}
