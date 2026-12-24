<p align="center">
  <img src="data/icons/canto.png" width="128" height="128" alt="Canto icon">
</p>

<h1 align="center">Canto</h1>

<p align="center">
  A GTK4 and libadwaita music player for the Linux desktop: Spotify, local music folders, and OpenSubsonic / Navidrome.<br>
  Your library, synced lyrics and listening flow, without visual clutter.
</p>

<p align="center">
  <sub>Canto is a fork of <a href="https://github.com/Diegovsky/riff">Riff</a> by Diego Augusto and contributors (descended from Spot by Alexandre Trendel), released under the MIT license.</sub>
</p>

<p align="center">
  <img src="data/screenshots/01-now-playing.png" alt="Canto playing Blinding Lights by The Weeknd, with the Now Playing panel open">
</p>

---

> [!NOTE]
> Spotify playback and catalog browsing require a **Spotify Premium** account (Canto is unofficial and not affiliated with Spotify). **Local Music Folders** and **OpenSubsonic / Navidrome** work completely offline or self-hosted with no Spotify account required.

## Download and install

No terminal needed on most Linux desktops:

1. **Download** [`canto-x86_64.flatpak`](https://github.com/gusthanks/canto/releases/latest/download/canto-x86_64.flatpak) from the [latest release](https://github.com/gusthanks/canto/releases/latest). On ARM (Raspberry Pi, Pinebook, Asahi), take [`canto-aarch64.flatpak`](https://github.com/gusthanks/canto/releases/latest/download/canto-aarch64.flatpak) instead.
2. **Double-click** the file. If your system's app store handles Flatpak (GNOME Software on Fedora, KDE Discover on KDE Plasma systems, and others), it opens the file.
3. Click **Install**, then open **Canto** from your app menu.

The first install also downloads the GNOME platform Canto runs on (about 1 GB on disk, shared with other Flatpak apps), so give it a few minutes. To update, download and double-click the newer file.

<details>
<summary>The double-click does nothing (Ubuntu, Arch, Omarchy and other systems without an app store for Flatpak)</summary>

Flatpak needs to be set up once: follow the steps for your system at [flatpak.org/setup](https://flatpak.org/setup/) (on Ubuntu: `sudo apt install flatpak`, then restart). Then, in the folder where you saved the file:

```sh
flatpak install --user canto-x86_64.flatpak
```

Open it from your app menu, or with `flatpak run io.github.gusthanks.Canto`.
</details>

<details>
<summary>Em português: como baixar e instalar</summary>

1. **Baixe** o arquivo [`canto-x86_64.flatpak`](https://github.com/gusthanks/canto/releases/latest/download/canto-x86_64.flatpak) (computador comum). Em ARM, como Raspberry Pi, use o [`canto-aarch64.flatpak`](https://github.com/gusthanks/canto/releases/latest/download/canto-aarch64.flatpak).
2. **Dê dois cliques** no arquivo. Se a loja de apps do seu Linux aceita Flatpak (GNOME Software no Fedora, KDE Discover no KDE Plasma e outras), ela abre o arquivo.
3. Clique em **Instalar** e abra o **Canto** pelo menu de apps.

Na primeira vez, ele também baixa a base do GNOME que o Canto usa (cerca de 1 GB no disco, compartilhada com outros apps Flatpak). Para atualizar, baixe o arquivo novo e dê dois cliques de novo.

Os dois cliques não fazem nada (Ubuntu, Arch, Omarchy)? Ative o Flatpak uma vez seguindo [flatpak.org/setup](https://flatpak.org/setup/) (no Ubuntu: `sudo apt install flatpak` e reinicie). Depois, na pasta do arquivo: `flatpak install --user canto-x86_64.flatpak`.
</details>

Building from source and the Arch Linux (AUR) packages: see [Building from source](#building-from-source).

## What Canto does

**Music Sources**
- Switch live in **Preferences -> Integrations -> Music Source** (or directly from the welcome screen) between **Spotify**, **Local Files** (FLAC, MP3, OGG and WAV; embedded covers and tags are read from FLAC, MP3 and OGG) and **Navidrome / Subsonic** servers (any OpenSubsonic server).
- Local Files and Navidrome / Subsonic are experimental, and Preferences marks them so: Spotify is the source Canto is tested with day to day.
- Local audio goes through the same DSP pipeline as Spotify (`symphonia` for FLAC, MP3 and OGG, a built-in reader for WAV -> 10-band EQ, pan, mono, pitch shift, and level meter).

**Lyrics**
- Synced lyrics from LRCLIB in the side panel or full screen with a sharp cover over a solid color picked from it. The active line lights up word by word (with real word timing when LRCLIB has it, an estimate otherwise).
- When LRCLIB doesn't have a song, the lyrics come from **Genius** instead (not synced), and the line above the lyrics says where they came from. You can turn this off in **Preferences -> Integrations**.
- Click a line to jump there, nudge the timing live, and translate lyrics into your language, shown under each line.
- **Genius** annotations: tap the mark next to a line to read what it means, right inside the lyrics.
- When no source has the lyrics: **Search the Web** in your language, or **Add Lyrics** to type/paste them or tap along line by line in **Sync While Listening**, a one-button sync studio, before publishing LRC timestamps to LRCLIB (only after confirming).

<p align="center">
  <img src="data/screenshots/03-lyrics-fullscreen.png" width="49%" alt="Full-screen lyrics beside the album cover over a solid background">
  <img src="data/screenshots/08-lyrics-translated.png" width="49%" alt="Lyrics with a translation under each line">
  <img src="data/screenshots/07-genius-annotation.png" width="49%" alt="A Genius annotation open on a lyrics line">
  <img src="data/screenshots/02-lyrics-panel.png" width="49%" alt="Synced lyrics in the side panel">
</p>

**Looks that follow your desktop**
- **Follow System** reads Omarchy, matugen, pywal, or wallust palettes live, and falls back to your native desktop theme and accent color (GNOME, KDE, COSMIC). Built-in themes too: Neutral (Adwaita), Green, OLED Dark, Warm Vinyl and Purple Night.
- Optional background tint taken from the album cover, plus an opt-in **Cover Accent on Controls** switch to apply a contrast-safe cover accent to buttons, sliders, and highlights.
- A player bar you can customize: right-click the buttons at its end, or open More Options -> **Customize Bar…**, to pick which buttons show and in what order.
- Built for tiled and narrow windows too: below 1100 sp the side panel floats as a drawer, the library collapses to covers beside it when space gets tight, and the player bar stays on one line while stepping buttons down.

<p align="center">
  <img src="data/screenshots/17-themes-grid.png" alt="The same Canto window in four Omarchy themes: Tokyo Night, Catppuccin Latte, Gruvbox and Rosé Pine, playing Make Noise by Greentea Peng">
  <br><sub>One window, four Omarchy themes (Tokyo Night, Catppuccin Latte, Gruvbox, Rosé Pine): Canto recolors live when the desktop theme changes.</sub>
</p>

**Listening**
- Now Playing panel with a big cover, a lyrics preview, the next track, how many times you played the song, album and artist (Last.fm), song credits and the song's story from **Genius**. The title takes you to the album, the artists to their pages, and clicking any album/playlist/artist header cover opens it in a fullscreen lightbox.
- Your Library as a list or a grid of covers, with pinned items, Recents and sorting, plus a collapsed sidebar that keeps only the covers, and an inline track filter (`Ctrl+F`) and a sort menu (original order, title, artist, duration) inside album and playlist pages.
- Reopens on the track you closed it on, right where it stopped. Nothing plays until you press play.
- Plays here or on any Spotify Connect device, such as a phone or a smart speaker (including adding tracks to the active Connect queue). On launch it follows the device that is already playing.
- Queue with **Recently Played** folded above Now Playing (updating immediately across skipped songs, Connect sync, and local/Subsonic playback, with a like heart on each track), drag reordering on local queues, saving the queue as a playlist, mini player window with 2 px seek bar and optional live synced lyric strip, track radio, a sleep timer, and **Your Stats** from Last.fm.
- Scroll over the volume slider (or the narrow bar's volume button) in 5% steps, filter an artist's releases directly under **Releases**, and click any artist name under an album or song cover.
- Spotify links open in Canto: "Open in app" on the Spotify website, a `spotify:` link anywhere, or an `open.spotify.com` link you copy. A song opens its album.
- Scrobbling to Last.fm and ListenBrainz, counting only real listening time, with an offline queue.

<p align="center">
  <img src="data/screenshots/09-credits-and-plays.png" width="49%" alt="Your play counts from Last.fm and song credits from Genius">
  <img src="data/screenshots/10-song-bio-genius.png" width="49%" alt="About This Song, the song's story from Genius">
  <img src="data/screenshots/04-library-grid.png" width="49%" alt="Your Library as a grid of covers">
  <img src="data/screenshots/11-your-stats.png" width="49%" alt="Your Stats from Last.fm">
</p>
<p align="center">
  <img src="data/screenshots/12-mini-player.png" width="400" alt="The mini player">
</p>

**Keyboard first**
- `Ctrl+K` command palette: instant saved-library search beside deduplicated catalog search, navigation, themes, devices, sleep timer, and track radio.
- Media keys (MPRIS), shortcuts for everything below, and touch gestures.

<p align="center">
  <img src="data/screenshots/05-command-palette.png" width="49%" alt="The Ctrl+K command palette with album covers">
  <img src="data/screenshots/06-preferences.png" width="49%" alt="Preferences">
</p>

**Sound** (when Canto plays audio itself)
- Gapless playback, a 10-band equalizer with presets, stereo balance, mono and pitch shift.

**For tinkerers**
- Optional visual bridge: a lock-free level meter and an atomic `$XDG_RUNTIME_DIR/canto/state.json` with active track, synced lyric, theme colors, and audio energy for Waybar, Quickshell, Eww, and external visualizers (zero cost when off; see [doc/VisualBridge.md](doc/VisualBridge.md)).
- Music providers sit behind a `MusicProvider` abstraction (see [doc/Providers.md](doc/Providers.md)).

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+K` | Command palette |
| `Ctrl+F` | Search, or filter the tracks on an album or playlist page |
| `Space` | Play / Pause |
| `Ctrl+[` / `Ctrl+]`, or `Ctrl+Shift+Left` / `Ctrl+Shift+Right` | Previous / Next track |
| `Ctrl+Left` / `Ctrl+Right` | Seek backward / forward |
| `Ctrl+Up` / `Ctrl+Down` | Volume up / down |
| `Ctrl+M` | Mute |
| `Ctrl+S` / `Ctrl+R` | Shuffle / Repeat |
| `Alt+Left` / `Alt+Right` | Back / Forward |
| `Alt+1` .. `Alt+5` | Now Playing, Artists, Albums, Playlists, Tracks |
| `F9` | Toggle sidebar |
| `F10` | Main menu |
| `Ctrl+,` | Preferences |
| `Ctrl+?` | Keyboard shortcuts |
| `Ctrl+Q` | Quit |
| `Ctrl+Shift+D` | Developer tools (debug builds) |

## Hyprland Tip: Silent Spotify Connect Background Mode

If you want Canto running silently at login as a ready Spotify Connect receiver on Hyprland without interrupting your current workspace, assign it to a special workspace silently:

```conf
# ~/.config/hypr/hyprland.conf
windowrule = workspace special:canto silent, match:class ^(io\.github\.gusthanks\.Canto(\.Devel)?)$
exec-once = [workspace special:canto silent] canto
```

With the Flatpak there is no `canto` command: use `flatpak run io.github.gusthanks.Canto` in its place.

Toggle the scratchpad whenever you want to bring Canto forward (for example `bind = SUPER, M, togglespecialworkspace, canto`).

## Hyprland Tip: Floating Mini Player

The mini player (player bar button or `Ctrl+K` -> **Mini Player**) is a window titled `Canto Mini Player`. Tiling window managers tile it like any other window; to keep it floating on top in a corner:

```lua
-- Omarchy, ~/.config/hypr/hyprland.lua
o.window({ title = "^Canto Mini Player$" }, {
  float = true,
  pin = true,
  size = { 360, 130 },
  move = { "(monitor_w-window_w-40)", "(monitor_h-window_h-40)" },
})
```

## BYOK API Setup Tutorials

Canto works out of the box for browsing your library, LRCLIB synced lyrics, lyrics from Genius when LRCLIB has none, and Genius search links. Everything below is Bring-Your-Own-Key (BYOK): keys stay on your computer (GSettings / keyring) and are only sent to their own official APIs.

### 0. Spotify Soloist (playback)

Some accounts can't play audio inside Canto itself (Spotify's DRM blocks it). For those, Canto plays through **Spotify Soloist**, Spotify's official windowless player for Linux (x86_64 and 64-bit ARM builds are downloaded and updated automatically by Canto; on other architectures, install Soloist manually or point `CANTO_SOLOIST_CMD` at it). Soloist needs a free developer key:

1. Follow Spotify's guide at [developer.spotify.com/documentation/soloist](https://developer.spotify.com/documentation/soloist) to create the key (Premium account).
2. Paste it into **Preferences -> Audio -> Spotify Soloist -> Soloist API Key** and press **Apply**. **Play Through Soloist** is already on by default.

Without a key, Canto shows a setup banner with an in-app guide, where the key can be pasted too, and falls back to the official Spotify app, which it starts in the background (it must be installed; its window is hidden on Hyprland only). A Canto installed as a Flatpak cannot start the Spotify app, so there Soloist is the only way for such an account.


### 1. Spotify OAuth & Connect

Canto uses Spotify's OAuth 2.0 PKCE flow (`crates/canto-auth/src/oauth2.rs`) and listens on the exact local redirect URI:

```text
http://127.0.0.1:8898/login
```

Default builds ship with an OAuth Client ID (`782ae96ea60f4cdf986a766049607005`) pre-configured. To use your own Spotify Developer application without rebuilding:

1. Open the [Spotify Developer Dashboard](https://developer.spotify.com/dashboard) and click **Create app**.
2. Under **Redirect URIs**, add `http://127.0.0.1:8898/login` and select **Web API**.
3. On the Canto login window, click **Use my own Client ID** and paste your **Client ID** (stored in GSettings), or launch Canto with `CANTO_SPOTIFY_CLIENT_ID=<your-client-id>` (overrides the saved setting).
4. Click **Log in with Spotify**. Approve in your browser and it will redirect back to `127.0.0.1:8898/login` automatically.

Note: Spotify restricted `/v1/recommendations` and `/v1/artists/{id}/related-artists` for many newer Client IDs starting in November 2024. Canto detects 403/404 responses automatically and builds Track Radio from artist top tracks and catalog searches with deduplication.

### 2. Genius (Credits, Samples & Liner Notes)

To display producers, writers and featured artists in the **Now Playing** side panel:

1. Open [genius.com/api-clients/new](https://genius.com/api-clients/new) and sign in if asked. In Canto, **Preferences -> Integrations -> Genius -> How to get token** opens the same page and has copy buttons for every value below.
2. Fill in the **New API Client** form and click **Save**:

   | Field | Value |
   | --- | --- |
   | App Name | `Canto` |
   | Icon URL | keep the default |
   | App Website URL | `http://localhost` |
   | Redirect URI | `http://localhost` |

3. On the next page, click **Generate Access Token** and copy the **Client Access Token**. Canto doesn't need the Client ID or Client Secret.
4. Paste it into **Preferences -> Integrations -> Genius -> Client Access Token**.

Results are cached locally on disk so revisiting a track requires zero repeated API calls.

### 3. Last.fm (Scrobbling)

1. Open [last.fm/api/account/create](https://www.last.fm/api/account/create) and create an API application (a callback URL is optional for desktop auth).
2. Copy your **API Key** and **Shared Secret** into **Last.fm API Key** and **Last.fm API Secret** under **Preferences -> Integrations -> Scrobbling**.
3. Click **1. Open Auth** to open Last.fm in your browser and approve Canto, then click **2. Complete** back in Canto to save your persistent session key.
4. Turn on **Enable Scrobbling** (and optionally **Scrobble Connect Devices** if you also want remote Connect speakers/phones tracked).

Canto tracks active listening duration only (ignoring pauses and duplicate Connect poll ticks) and scrobbles after `min(duration / 2, 240s)` for tracks at least 30 seconds long. Offline plays are queued locally (up to 500 entries) and retried automatically.

### 4. ListenBrainz (Scrobbling)

1. Open [listenbrainz.org/settings](https://listenbrainz.org/settings/) while signed in.
2. Copy your **User Token** and paste it into **Preferences -> Integrations -> ListenBrainz User Token**.
3. Turn on **Enable Scrobbling**.

You can enable Last.fm, ListenBrainz, or both simultaneously.

## Building from source

Most people want the Flatpak above ([Download and install](#download-and-install)). Arch Linux / AUR PKGBUILD templates live in [`packaging/aur/`](packaging/aur/README.md) (not on the AUR yet). To build from source:

```sh
./scripts/setup-dev.sh    # install system build dependencies
./scripts/build.sh dev    # compile a debug build with Meson + Cargo
./scripts/build.sh test   # unit tests and Clippy (not the GTK tests)
```

The GTK tests need a headless Broadway display, so `./scripts/build.sh test` skips them. Run them with `scripts/dev/gtk-tests.sh`, or run the whole check loop with `scripts/dev/round.sh`.

To install into `~/.local` (close Canto first):

```sh
./scripts/build.sh release --install
```

See the [Development Guide](doc/Development.md) for architecture notes, feature flags, and developer tools (`Ctrl+Shift+D`).

## Contributing

Contributors and AI agents: start at [AGENTS.md](AGENTS.md), then read [CONTRIBUTING.md](CONTRIBUTING.md).

## Acknowledgements

- [Riff](https://github.com/Diegovsky/riff) by Diego Augusto and contributors, and [Spot](https://github.com/xou816/spot) by Alexandre Trendel, which Canto is forked from (MIT).
- [ytm-rs](https://github.com/grapedjuice/ytm-rs) by grapedjuice and contributors, studied as a reference. Canto does not include ytm-rs code.

## Code of Conduct

This project follows the [GNOME Code of Conduct](https://conduct.gnome.org).
