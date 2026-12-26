use crate::config;
use gettextrs::gettext;

pub fn setup_about(about: libadwaita::AboutDialog) {
    setup_credits(&about);
    setup_issue_link(&about);
}

fn setup_credits(about: &libadwaita::AboutDialog) {
    let authors: Vec<&str> = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/AUTHORS"))
        .trim_end_matches('\n')
        .split('\n')
        .collect();
    let translators =
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/TRANSLATORS")).trim_end_matches('\n');
    let artists: Vec<&str> = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/ARTISTS"))
        .trim_end_matches('\n')
        .split('\n')
        .collect();
    about.set_version(config::VERSION);
    about.set_developers(&["Gustavo Costa https://github.com/gusthanks"]);
    about.set_designers(&["Gustavo Costa https://github.com/gusthanks"]);
    about.set_translator_credits(translators);
    // Canto grew out of Riff (and Riff out of Spot): their people come along
    // translators: Heading in the About window's credits, followed by the project Canto is based on.
    about.add_acknowledgement_section(
        Some(&gettext("Based On")),
        &["Riff, by Diego Augusto https://github.com/Diegovsky/riff"],
    );
    // translators: Heading in the About window's credits: the people who made Riff and Spot.
    about.add_credit_section(Some(&gettext("Riff and Spot Developers")), &authors);
    // translators: Heading in the About window's credits: the artists who drew for Riff and Spot.
    about.add_credit_section(Some(&gettext("Riff and Spot Artists")), &artists);
    about.add_legal_section(
        "Riff",
        Some("© 2020 Alexandre Trendel and the Riff contributors"),
        gtk::License::MitX11,
        None,
    );
}

fn setup_issue_link(about: &libadwaita::AboutDialog) {
    about.connect_activate_link(|_, uri| {
        if uri.starts_with("https://github.com/gusthanks/canto/issues") {
            report_issue();
            true
        } else {
            false
        }
    });
}

/// Opens the browser to a pre-filled "new issue" page on the project's
/// GitHub tracker, with system information and a bug report template.
pub fn report_issue() {
    let body = issue_body(&gather_system_info(), &log_file_for_report());

    let url = format!(
        "https://github.com/gusthanks/canto/issues/new?labels=bug&body={}",
        percent_encoding::utf8_percent_encode(&body, percent_encoding::NON_ALPHANUMERIC)
    );

    // Detached: a launcher that waits (as the portal one in a Flatpak can)
    // must not hold the window
    let _ = open::that_detached(&url);
}

/// Where this session's log is, as the report says it: the real file (in a
/// Flatpak it is under `~/.var/app`), with the home folder written as `~` so
/// the user's name stays out of a public issue.
fn log_file_for_report() -> String {
    home_as_tilde(
        &crate::session_log::log_dir().join("canto.log"),
        &glib::home_dir(),
    )
}

fn home_as_tilde(path: &std::path::Path, home: &std::path::Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// The text the new issue opens with. Canto logs to a file, not to the
/// journal (see `session_log`), so the report names that file.
fn issue_body(system_info: &SystemInfo, log_file: &str) -> String {
    format!(
        "**Describe the bug**\n\
         A clear and concise description of what the bug is.\n\n\
         **To Reproduce**\n\
         Steps to reproduce the behavior:\n\
         1. Go to '...'\n\
         2. Click on '....'\n\
         3. Scroll down to '....'\n\
         4. See error\n\n\
         **Screenshots**\n\
         If applicable, add screenshots to help explain your problem.\n\n\
         **General information:**\n\
         - Distribution: {distro}\n\
         - Installation method: {install_method}\n\
         - Canto Version: {version}\n\
         - Arch: {arch}\n\
         - Desktop: {desktop}\n\
         - Display server: {display_server}\n\
         - Device used: \n\n\
         **Logs:**\n\
         Canto keeps the log of this session in the file `{log_file}`, and the \
         session before it in `canto.prev.log` in the same folder. Opening Canto \
         again starts the file over, so after a crash copy it before you reopen \
         the app. Please paste the relevant part below. It can name what you \
         played or searched for: cut what you would rather not post.\n\
         <details><summary>Log output</summary>\n\n\
         ```\n\
         (paste logs here)\n\
         ```\n\n\
         </details>\n\n\
         **Additional context**\n\
         Add any other context about the problem here.",
        distro = system_info.distro,
        install_method = system_info.install_method,
        version = system_info.version,
        arch = system_info.arch,
        desktop = system_info.desktop,
        display_server = system_info.display_server,
    )
}

struct SystemInfo {
    version: String,
    distro: String,
    arch: String,
    desktop: String,
    display_server: String,
    install_method: String,
}

fn gather_system_info() -> SystemInfo {
    let version = config::VERSION.to_string();
    let arch = std::env::consts::ARCH.to_string();

    let distro = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|contents| {
            contents
                .lines()
                .find(|line| line.starts_with("PRETTY_NAME="))
                .map(|line| {
                    line.trim_start_matches("PRETTY_NAME=")
                        .trim_matches('"')
                        .to_string()
                })
        })
        .unwrap_or_else(|| format!("{} {}", std::env::consts::OS, arch));

    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let display_server = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let install_method = if std::path::Path::new("/.flatpak-info").exists() {
        "Flatpak".to_string()
    } else {
        "Native".to_string()
    };

    SystemInfo {
        version,
        distro,
        arch,
        desktop,
        display_server,
        install_method,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_report_names_the_log_file_not_the_journal() {
        let info = SystemInfo {
            version: "0.0.0".to_string(),
            distro: "Test Linux".to_string(),
            arch: "x86_64".to_string(),
            desktop: "GNOME".to_string(),
            display_server: "wayland".to_string(),
            install_method: "Native".to_string(),
        };

        let body = issue_body(&info, "~/.local/state/canto/canto.log");

        // The app logs to a file (session_log): journalctl shows nothing
        assert!(body.contains("`~/.local/state/canto/canto.log`"));
        assert!(body.contains("canto.prev.log"));
        assert!(!body.contains("journalctl"));
    }

    #[test]
    fn the_report_keeps_the_home_folder_out_of_the_log_path() {
        let home = Path::new("/home/someone");

        assert_eq!(
            home_as_tilde(
                Path::new(
                    "/home/someone/.var/app/io.github.gusthanks.Canto/.local/state/canto/canto.log"
                ),
                home
            ),
            "~/.var/app/io.github.gusthanks.Canto/.local/state/canto/canto.log"
        );
        assert_eq!(
            home_as_tilde(Path::new("/var/state/canto/canto.log"), home),
            "/var/state/canto/canto.log"
        );
    }
}
