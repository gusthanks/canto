# Pitfalls

Traps that cost real time in Canto, with how to spot them and where the fix
lives. Each entry: what you see, why, what to do, and the file to look at. Add
a new one in the same commit as its fix. How to test is in
[`Testing.md`](Testing.md); the hard rules are in [`AGENTS.md`](../AGENTS.md).

## 1. GTK 4.24 and libadwaita layout

**A CSS class or margin changed during an allocation.** You see "attempt to
allocate GtkToggleButton with width -5" or "gtk_widget_measure: assertion
'for_size >= -1' failed". A class added inside a size-allocate (a container
that refits before allocating its children) brings CSS margins after the child
was measured. Set margins as widget properties (`set_margin_start`), which
queue a fresh measure. See `apply_rail` in `src/app/components/shell/layout/mod.rs`.
The GTK tests fail on any negative allocation (`src/app/components/gtk_tests/mod.rs`).

**A filtered FlowBox child still counts.** Cards a `set_filter_func` hid keep
their old place, and code that walks the children pushes the shown ones a
column over. FlowBox hides filtered children with `set_child_visible(false)`,
which `should_layout()` ignores. Test both: `c.should_layout() &&
c.is_child_visible()`. See `align_cells` in
`src/app/components/widgets/card_list/card_grid.rs`.

**FlowBox or ListBox with a model ignores sort and filter functions.** The test
passes; only the app log says "GtkFlowBox with a model will ignore sort and
filter functions". Filter the model itself (`gtk::FilterListModel` with a
`CustomFilter`) and look items up by their index in that model. See
`src/app/components/shell/navigation_panel/navigation_panel.rs`.

**A hidden child does not pass `vexpand` up.** Swapping a viewport's child for a
box and hiding the list that had `vexpand` makes the `ScrolledWindow` shrink to
its minimum and cut the rest. Put `set_vexpand(true)` on the wrapping box too.

**An `Adw.WrapBox` child that starts hidden never comes back.** Showing it
later with `set_visible(true)` leaves it at zero width: nothing draws and no
warning is logged. Keep the child visible and let it be empty instead (an
empty box takes no space). See `trailing_buttons` in
`src/app/components/widgets/details_page/header.blp`, check
`assert_header_track_controls_show` in `src/app/components/gtk_tests/library.rs`.

**A pixel row shared at a fractional scale.** Two widgets clipped by the same
rounded edge (the page bar and the list scrolling under it) both draw the
edge's half-covered pixel row, and the one underneath shows through. Start
the one underneath a pixel further in. See `keep_top_edge_clean` in
`src/app/components/widgets/details_page/widget.rs`, check
`assert_details_page_top_edge_clean`; only a real screen at scale 1.6 shows
the row itself.

**`overflow` is not a CSS property.** The log says "No property named
overflow". It is a widget property: `overflow: hidden;` in the `.blp`, or
`set_overflow(gtk::Overflow::Hidden)`.

**`border-radius` does not clip a `GtkImage` or `GtkPicture`.** Wrap it in a
`Box` with `overflow: hidden` and put the class on the box.

**A shadow cut into a hard rectangle.** Some parent clips what passes its edge.
Do not clip the widget that has the shadow: round an inner child and keep the
shadow outside. Walk the whole chain: `Adw.BreakpointBin` clips by default
(`overflow: visible` in `src/app/components/widgets/details_page/header.blp`),
and a custom widget may clip in Rust (`grep -rn set_overflow`).

**A user setting and a breakpoint both drive `visible`.** One overwrites the
other. Wrap the control in a `Box` named `<name>_slot`: the setting binds the
slot's `visible`, the breakpoint keeps the inner widget's.

**A popover parented in Rust outlives its parent.** GTK warns at close, or the
test process crashes. Keep it in a `RefCell<Option<gtk::Popover>>` and call
`unparent()` in the widget's `dispose`.

**`Adw.Dialog` opens as its own window.** `present(Some(parent))` hosts the
dialog inside the parent only when the parent is an Adw window
(`libadwaita::Window` or `ApplicationWindow`); a plain `gtk::Window` gets a
separate floating one, so a test sees the wrong layout. Host test dialogs in
an Adw window, as `assert_add_lyrics_window` in `src/app/components/gtk_tests/lyrics.rs` does.

**`AdwBin` ignores your `measure`.** A widget that must be square by its width
(height-for-width) gets a height that ignores the width. Call
`set_layout_manager(None)` in `constructed`, or the Bin's layout manager
measures instead (see `src/app/components/shell/layout/clip_bin.rs`).

**`GtkSpinner` ignores `-gtk-icon-source`.** For an animated icon use a `Box`
with `background-image: -gtk-icontheme("name")`.

**A button inside a button never gets the click.** Use a `gtk::Image` with a
`GestureClick` that claims the sequence (`EventSequenceState::Claimed`) and sets
the pointer cursor.

**A child found by position breaks silently.** Adding a widget to a row shifts
`first_child`/`last_child`, and the old code reads the wrong one (a translation
line vanished). Find children by CSS class; see `child_with_class` in
`src/app/components/pages/lyrics/widget.rs`.

**Moving buttons between header bars scrambles their order.** `pack_start` and
`pack_end` append at the end of the side: remove and repack the neighbours too,
in order. A button outside a header bar needs the `flat` class.

**A selectable label shows fully selected.** It takes the window's first focus,
so its whole text renders highlighted. Do not `set_selectable(true)` on text
that is only read.

**The `pill` class is huge.** Adwaita gives it 32 px of padding. Inline links
and chips use `info-pill` from `src/app.css`, in a `FlowBox` with `hexpand`
whose children have `halign: start`.

**The theme pads a control.** A wide gap next to a slider is the theme's
`scale { padding }`, not the box's `spacing`. Read the real rule from
libadwaita (`strings libadwaita-1.so | grep -oE "scale[^{]{0,60}\{[^}]{0,200}\}"`)
and override it by the widget's class.

**The overlay scrollbar moves on hover.** On hover libadwaita paints a trough
and widens the slider and its margins, so the bar shifts over buttons. Keep the
same trough margin and slider size with and without `.hovering`; never change
the slider's own margin (libadwaita uses it for the click area). Rule in
`src/app.css`, check `assert_scrollbar_stays_put` in `src/app/components/gtk_tests/shell_layout.rs`.

**Panes libadwaita creates are not in the `.blp`.** `.sidebar-pane` and
`.content-pane` of an `OverlaySplitView` exist only at runtime: find them among
the split's children by class and set their overflow in code.

**The floating pane's class depends on the libadwaita version.** A collapsed
`OverlaySplitView` marks its sidebar pane `.overlay-pane` from libadwaita 1.10
and `.background` in 1.9, which is what the Flatpak runtime (GNOME 50) ships.
A rule written for one alone drew the drawer without its frame in the Flatpak
and passed on a machine with 1.10. Match both, as the drawer rules in
`src/app.css` do. The canto-tests workflow runs the GTK tests on 1.9; check
`assert_drawer_layout` in `src/app/components/gtk_tests/shell_layout.rs`.

**A tick callback that never ends keeps the window drawing.** GTK runs the
frame clock for as long as a widget has a tick callback, so one that always
returns `ControlFlow::Continue` wakes the app on every frame with nothing on
screen moving: two of them made the main thread wake 180 times a second at
rest (24/12). End the callback when its work is done and start it again from
what can change the answer: the end of an allocation (`set_on_allocated` in
`src/app/components/widgets/card_list/card_grid.rs`), or the clock's
after-paint signal, which only runs on frames the window draws anyway
(`align_top_center_with_sidebar` in `src/app/components/shell/layout/mod.rs`).
The "App opens" job of canto-tests shows the main thread's wakeups at rest.

**The `.blp` default shows in tests.** Code that fills a widget may not run in a
test, so the default from the `.blp` renders. When removing a text or icon,
clear the `.blp` default too, not only the Rust setter.

**`Adw.PreferencesDialog` search still shows hidden groups and rows.**
Libadwaita's built-in Preferences search indexes every preference row (`Adw.ActionRow`,
`Adw.SwitchRow`, `Adw.ComboRow`, `Adw.SpinRow`) attached to a visible
`Adw.PreferencesPage`, even after calling `set_visible(false)` on the group or
the row itself: clicking such a result leads nowhere. Detach inactive
groups/rows with `PreferencesPage::remove` / `PreferencesGroup::remove` while
keeping strong Rust references so they can be re-attached later
(`sync_audio_page_layout` in `src/app/components/pages/settings/settings.rs`).

**A menu runs off the screen.** A tall popover opened mid-window is cut at the
bottom edge: there is room neither below nor above the click, and the
compositor (Hyprland) does not slide or shrink the popup as GTK asks. Place it
yourself before `popup()`: `popup_at` or `fit_popover` in
`src/app/components/popup_fit.rs`, never a bare `set_pointing_to`.

**The tests' display server can crash on GTK 4.24.** `gtk4-broadwayd` 4.24.2
(the GNOME 51 job) dies with a segmentation fault in its decode_nodes function
(`gdk/broadway/broadway-server.c:1891`): the test process asks it to reuse a
drawing node it no longer holds for that window, the check that would catch
that is compiled out of Fedora's build, and the missing node is read. Every
later test then fails with "The default GDK display must exist". Seen three
times out of three when a test that presents the real `window.ui` ran right
after the lyrics tests, and never on GTK 4.22 or when that test ran alone. Why
the node is missing is not known, and Broadway is no longer maintained (it is
retired in GTK 5), so the cure is the order: the update banner's check lives in
`gtk_tests/app_update.rs`, whose name runs it first. A new check that presents
`window.ui` goes in a module that runs after `now_panel`, as `settings` and
`shell_layout` do, or in that one. It is a fault of the test display, not of
Canto on a desktop, which never uses Broadway.

## 2. Events and signals

**`gdk::Event` is not a GObject.** `and_downcast()` does not compile on it. Use
`controller.current_event().and_then(|e| e.downcast::<gdk::ScrollEvent>().ok())`.
See the volume scroll in `src/app/components/shell/playback/playback_widget.rs`.

**Natural scrolling arrives inverted.** With natural scrolling, fingers going
up send a scroll down, so the volume moved against the hand. Read
`ScrollEvent::relative_direction()`: `ScrollRelativeDirection::Inverted` means
flip the steps (`scroll_steps` in the same file). Some Wayland compositors
(such as Hyprland) always send `Identical` even when natural scrolling is on:
read `ScrollEvent::unit()` on the raw event (not `EventControllerScroll::unit()`,
which reports `Wheel` under `DISCRETE`) to tell touchpad (`Surface`) from mouse
wheel (`Wheel`), and check the compositor's `natural_scroll` option via
`hyprctl -j getoption` when `HYPRLAND_INSTANCE_SIGNATURE` is set
(`is_natural_scroll`).

**A label's `activate-link` opens the browser.** The default handler runs
whenever no handler returned `Propagation::Stop`. A test that emits
`activate-link` must connect its own last handler that records the URI and
stops the emission, or the run opens a real browser. See the card test in
`src/app/components/gtk_tests/library.rs`.

**`win.*` actions are out of reach from outside.** `gapplication action`
reaches only `app.*`, and refuses names with an underscore; call
`org.gtk.Actions.Activate` over D-Bus with `gdbus` instead.

## 3. Rust (every crate is edition 2021)

**A `use` added under `#[cfg(...)]` inherits it.** Inserting a `use` at the top
of a file right below an attribute makes the attribute apply to the new line:
the debug tests build, the release build breaks. Check the line above.

**`Bin::child()` is ambiguous with `ButtonExt::child`.** With the gtk prelude in
scope, the error is "IsA<Button> not implemented for Bin". Call
`libadwaita::prelude::BinExt::child(&bin)`.

**A custom widget without `@implements` does not compile.** `impl WidgetImpl`
fails with E0277 on `IsA<Buildable>`. Declare `@extends gtk::Widget,
@implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget`.

**State enums have no `PartialEq`.** Compare events in tests with `matches!`
(`events.iter().any(|e| matches!(e, ...))`). Do not derive it just for a test.

**`"#text"` closes a raw string.** Last.fm JSON in `r#"..."#` ends early at
`"#`, and the error points elsewhere. Use `r##"..."##`.

**rustfmt on a `mod.rs` formats its submodules.** Files you did not touch show
up modified. Put formatting in its own `style:` commit.

## 4. Translations, icons and settings

**A path-qualified `gettextrs::gettext("...")`.** The local xgettext finds it,
the CI's older one does not, and CI fails with "used but not defined". Import
the function and call it plainly; `scripts/checks/check-translations.sh` bars
the qualified form.

**A new file's strings never reach the `.po`.** List every file with
translatable strings in `po/POTFILES`.

**`update-po` guesses.** Similar strings get a wrong translation marked fuzzy.
Review every fuzzy entry; `scripts/dev/po-set.py` does not fill plural entries
(`msgid_plural`): set `msgstr[n]` by hand.

**An icon that only your desktop has.** It renders empty elsewhere and
`scripts/checks/check-icons.sh` fails. Bundle it in `src/canto.gresource.xml`,
or use a name GTK or libadwaita ships. The gate also fails on a bundled icon
GTK already ships (`go-*`, `pan-*`) and on one nothing uses. Some icon themes
replace generic names (queue, menu), so own icons are named `canto-*`, drawn
with fills only.

**A new GSettings key aborts the app.** Reading a key the compiled schema lacks
panics ("key ... not in schema"). Add it to `data/io.github.gusthanks.Canto.gschema.xml`
and validate with `glib-compile-schemas --strict --dry-run data/`.

**A window title that window-manager rules match got translated.** The rule
stops matching. Keep such titles untranslated (`src/app/components/shell/mini_player.rs`).

## 5. Spotify Web API and playback

**411 Length Required.** PUT and POST without a body (pause, next, seek,
volume) are refused. `LoggingMiddleware` in
`crates/canto-api/src/http/api_client.rs` sends an empty body with
`Content-Length: 0`; new calls go through that client.

**500 on `/me/player/play`.** The generated client turns a `None` body into the
text `null`. Send `StartAUsersPlaybackRequest::new()` (`{}`) to resume;
`give_bodyless_writes_a_length` swaps `null` for an empty body everywhere else.
Fix this kind of error once, in the middleware.

**An empty queue while a song plays.** `GET /me/player/queue` sometimes returns
no `currently_playing`. `get_queue_if_changed` in `src/connect/player.rs` fetches
the track and puts it first.

**The queue endpoint has no history.** It lists only the current and next
songs; replacing Canto's queue with it kills "previous". Keep Canto's own queue
when Canto started the context (`kept_own_queue` in
`src/app/state/playback_state.rs`), and fall back to `RemoteSkip`.

**`NoToken` at startup.** Requests made while the app opens can run before the
login. Retry on an event that only comes after the login, not on a timer, and do
not count the error against rate limits.

**Everything 401 after a suspend.** Tokio timers do not advance during suspend,
so a sleep until the token expires wakes late. Wait on the wall clock in short
steps: `wait_until` in `crates/canto-auth/src/oauth2.rs`. Any long wait for a
time of day follows that pattern.

**Playback state also arrives as `*Synced` events.** A widget that listens only
to `PlaybackResumed`, `PlaybackPaused` and `TrackChanged` stays "paused" after a
device switch or when Canto opens on a playing song. Also handle
`PlayStateSynced`, `TrackSynced` and `SwitchedDevice` (see
`src/app/components/level_bars.rs`).

**A Connect thread that freezes.** Holding a `last_state` read guard (or a
reference taken from it) across `.await`, or into a helper that writes state,
deadlocks every command. Clone the state first (`src/connect/player.rs`).

**Asking moves the queue.** `Queue::advance` changes state even when there is no
next song. Ask with `has_next()` (`crates/canto-core/src/play_queue/queue.rs`).

**A transfer that pauses.** `PUT /me/player` with `play: false` arrives paused,
and a sleeping speaker answers 404 for a few seconds. Pass whether it was
playing, skip the transfer when the device is already active, and never drop
the transfer's result.

**Lyrics words blink.** Remote positions arrive late; ignore jumps under
`POSITION_JITTER_MS` on the same playing track (`src/app/state/playback_state.rs`).

## 6. Lyrics, Genius and Last.fm

**A cached struct gains a field and shows it empty for days.** Add
`#[serde(default)]` and bump the cache key: `CACHE_VERSION` in
`crates/canto-api/src/lyrics/cache.rs`, `genius_song_v3_` in
`crates/canto-api/src/genius/mod.rs`.

**A rejected Genius or Last.fm key looks like a Spotify session problem.** Both
arrive as `DomainError::AuthExpired`, the same error as an expired Spotify
session. Handle it where the call was made (credits card, scrobbler) and tell
the user which key was refused; never let it reach the global handler
(`resolve_api_call` in `src/app/components/mod.rs`), which treats it as
Spotify's. A rejected scrobble stays queued, never dropped.

**Last.fm data is noisy.** A track's `wiki` can be about something else,
`duration` can be `0`, and symbols like `+` come back changed: prefer the
album's wiki and the artist's bio, and match names normalized.

**Folding long text with `set_lines` and ellipsize.** With paragraphs the cut
barely shows and "Show more" looks dead. Fold by whole paragraphs and swap the
markup.

## 7. Git and shell

**Partial commits with `git apply --cached --unidiff-zero`.** Line numbers
shift, a hunk lands inside another function, and `main` stops compiling while
the local build (the whole file) passes. Copy the file aside, write the version
without the extra part in place, check it builds, commit, restore the copy.

**`pkill -f <text>` kills your own shell.** It matches the command line that
runs it. List PIDs in one call, kill by number in the next. The same goes for a
`pgrep -f` wait loop on the same line as the command it waits for: put the
loop in a script.

**A comment that starts with "shellcheck" is a directive.** CI's ShellCheck
fails with SC1073 "Couldn't parse this shellcheck directive" on a plain
comment such as `#   shellcheck    runs on every file`. Start the line with
another word or a dash. Without `shellcheck` on the machine the local gate
fails as missing, so run it with `uvx --from shellcheck-py shellcheck` before
pushing a script. See `scripts/checks/check-quality.sh`.

## 8. Flatpak sandbox

**`XDG_*_HOME` point into `~/.var/app` inside a Flatpak.** A file another
program keeps under `~/.config`, `~/.cache` or `~/.local/state` (a theme
palette, for one) is not under `XDG_CONFIG_HOME` and friends in the sandbox, so
"Follow System" found no palette in the installer while it worked in a native
build. A `--filesystem` entry alone does not fix it: Flatpak mounts the folder
at its host path. Resolve host folders with `desktop_xdg_dir` in
`src/app/theme.rs`, give each one an entry in both manifests in `flatpak/`, and
add it to `scripts/checks/check-flatpak-sandbox.sh`, which reads them from
inside the built Flatpak on GitHub.

**A folder that gets replaced cannot be shared by itself.** A `--filesystem`
entry is a bind mount of the folder as it was when Canto started. Omarchy
replaces its `theme` folder on every theme switch, so the manifests share the
folder above it; sharing `theme` alone would show the old colors until a
restart.

**The runtime folder is private too.** Only a folder the manifests share with
an xdg-run entry reaches the host: the Visual Bridge file lives in its own
`canto` folder for that reason (`runtime_state_path` in
`src/app/components/visual_bridge.rs`). A new file for another program needs
its own entry, or goes into that folder. Flatpak shares the folder at its host
path, and the sandbox always looks under /run/user/UID: on a system whose
`XDG_RUNTIME_DIR` is somewhere else, a bar widget does not see the file of a
Canto installed as a Flatpak.

**There is no Spotify app inside a Flatpak.** The fallback of an account that
cannot play inside Canto starts the program `spotify`, and a sandbox has none
and cannot run the host's. A notice on that path must not promise or ask for
the Spotify app: `use_player_here` in `src/connect/player.rs` asks
`is_installed` in `src/connect/official.rs` first and, with nothing to start,
says what Soloist is missing (`no_player_reason`). Soloist is the path meant
for the sandbox: Canto downloads it into its own data folder, and the tools
for that are checked from inside the installer. Its sound from inside a
Flatpak was not heard yet.

**A keyring call can wait forever, and the player waits with it.** The
player handles its commands one at a time. A first start finds no saved
login, logs out and clears the keyring; inside a Flatpak that call goes to
the desktop's Secret portal. On a Hyprland notebook every "Log in with
Spotify" click after it sat in the queue: twelve "login started" lines in the
log, no browser, no error (that the portal was the silent part is read from
that log and the code, not confirmed on the machine). Every keyring call of
`crates/canto-auth` now runs under `Patience::run` in
`crates/canto-auth/src/patience.rs`: a time limit, a line in the log when it
is hit, and a keyring that stayed silent is left alone for a minute. The
login then works for the session and is asked for again next time. Do not
await a keyring call from the player without it.

**Inside a Flatpak, open the keyring once.** There the keyring is a file in
the app's own data folder, and every `Keyring::new()` asks the desktop's
Secret portal for its key. The log of that notebook had one "keyring is
empty" line where a whole logout writes two (the login, then the session
token): the first question was answered and the second never was. Inside a
sandbox `crates/canto-auth/src/vault.rs` now keeps the first keyring that
opened and hands it to the login, the session token and the Soloist key, so a
run asks the portal once. Outside a sandbox nothing is kept: that keyring
holds a connection that belongs to the runtime that made it, and the Soloist
key is read on a runtime of its own.

**A Flatpak Canto must not reach the desktop's keyring.** Until 0.1.5 the
Flatpak had `--talk-name=org.freedesktop.secrets`, and reading the login
there ran the migration of the `oo7` crate, which moves every matching entry of the desktop's
keyring into the app's file and deletes it from the desktop. A Canto
installed outside the sandbox files its login under the same name, so the
second start of a logged-in Flatpak Canto would have logged the other one
out. The Flatpak no longer migrates and no longer has that permission;
`scripts/checks/check-flatpak-sandbox.sh` fails if it comes back. Someone
moving from one install to the other logs in once more.

**A program that opens a link can wait forever.** `open::that` runs
xdg-open and returns when it exits. Inside a Flatpak that program asks the
desktop's portal and waits for the answer: with a portal that does not reply,
the call does not return. Called from a click handler it holds the login
window before the text that says where the login went is even drawn, so "Log
in with Spotify" seems to do nothing (reported from a Hyprland notebook; that
the portal was the silent part there was not confirmed). Never
call it on the main loop: `open_in_browser` in
`src/app/components/pages/login/login.rs` runs the launcher on a worker
thread, gives it and then the desktop a few seconds each, and the window
keeps its "Copy Link" either way. The other links use `open::that_detached`,
which does not wait.

**An update notice is the portal's, and it can take half an hour.** Inside a
Flatpak, `AppUpdate` (`src/app/components/app_update.rs`) asks Flatpak's
portal for an update monitor and waits for its signals. The portal looks every
30 minutes, counted from the first app that asked, never at once and never on
a metered connection, and it offers no "look now". Do not add a timer or a
request of Canto's own to make the notice faster: at rest Canto wakes for
nothing, and the portal is the only one that can install what it finds.
Outside a Flatpak nothing is checked: the package manager owns the update.

**The update dialog and its answer belong to the system.** The first
`Update` makes the portal ask "Update Canto?" in a dialog of the desktop
(any installed portal backend with the Access interface, such as
xdg-desktop-portal-gtk). With no such backend, or after a "Deny" (the portal
remembers it; `flatpak permission-reset io.github.gusthanks.Canto` brings the
question back), the update fails and the banner says where to update instead.
The portal also refuses an update whose manifest asks for more than the
installed one has (a new `--filesystem` entry, for one): a release that adds a
permission cannot be installed from inside Canto, only with the system's
tools.

**The portal's `Spawn` needs the three standard streams.** Called with no
descriptors, the portal numbers its own descriptor for the environment 0 and
`flatpak run` refuses it ("--env-fd: Cannot use reserved file descriptor 0, 1
or 2", in the portal's log only): the update was installed and no Canto came
back. `standard_streams` in `src/app/components/app_update.rs` sends them, as
libportal does.

**A Canto started by the one it replaces must not find it.** A second launch
hands its arguments to the running Canto and ends (`canto_already_running` in
`src/main.rs`), and an MPRIS name still taken leaves the new one without
MPRIS for good. The restart sets `TAKEOVER_ENV` on the new process, which then
waits for the old one's names to be free (`wait_for_previous_canto`). In
`scripts/checks/check-flatpak-update.sh` the old Canto was always gone first,
with or without the wait: it is there for a shutdown that takes longer.

**A sandbox does not start in a chroot.** The kernel refuses a user namespace
to a process inside a chroot, so `flatpak run` fails there with "No
permissions to create a new namespace" whatever the privileges. A container,
or a root entered with pivot_root, works.
