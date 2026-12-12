//! A person's own settings for every TCS window: the theme they are drawn in.
//!
//! One file for every program -- tcs-moc, tcs-sim, tcs-cfge and the rest --
//! `settings.yaml` in the `tcs` directory of the person's configuration
//! directory: `$XDG_CONFIG_HOME/tcs/settings.yaml`, or
//! `~/.config/tcs/settings.yaml` where `XDG_CONFIG_HOME` is not set, as the
//! XDG Base Directory Specification says. It is not a configuration: nothing
//! in it flies, and two people reading one configuration may each read it in
//! their own theme.
//!
//! It is read pickily, as every TCS file is: a key that is not one of the
//! settings, or a value that is not one of a setting's, is refused, naming
//! the file and the line, rather than passed over; a person who wrote
//! `theme: drak` is told so rather than shown the light theme with no word
//! why. A file that is not there, or that says nothing, is the defaults.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

/// A theme a person may choose: the colours every window is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Dark words on white: the default.
    #[default]
    Light,
    /// Light words on a near-black.
    Dark,
    /// Black words on white, every step of text at least 7 to 1 from the
    /// window, WCAG's AAA.
    HighContrast,
}

/// The settings, as the file states them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// The theme every window is drawn in: `light`, `dark` or
    /// `high_contrast`; `light` where the file does not say.
    #[serde(default)]
    pub theme: Theme,
}

/// The settings read when the program started, by [`load`].
static LOADED: OnceLock<Settings> = OnceLock::new();

/// Where the settings file is, from the environment.
///
/// # Returns
///
/// The file's path, or `None` where neither `XDG_CONFIG_HOME` nor `HOME`
/// says where the person's configuration directory is.
pub fn path() -> Option<PathBuf> {
    path_of(
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    )
}

/// Where the settings file is, from the two variables that say.
///
/// Apart from [`path`] so that it can be checked. An `XDG_CONFIG_HOME` that
/// is empty or not absolute is passed over, as the XDG Base Directory
/// Specification says it is to be, for `$HOME/.config`.
///
/// # Arguments
///
/// * `xdg`  - The value of `XDG_CONFIG_HOME`, if it is set.
/// * `home` - The value of `HOME`, if it is set.
///
/// # Returns
///
/// The file's path, or `None` where neither says.
pub fn path_of(
    xdg: Option<OsString>,
    home: Option<OsString>,
) -> Option<PathBuf> {
    let base = match xdg.map(PathBuf::from) {
        Some(xdg) if xdg.is_absolute() => xdg,
        _ => {
            let home = PathBuf::from(home.filter(|home| !home.is_empty())?);
            home.join(".config")
        }
    };
    Some(base.join("tcs").join("settings.yaml"))
}

/// Reads the settings from a file.
///
/// # Arguments
///
/// * `path` - The file.
///
/// # Returns
///
/// The settings: the defaults where the file is not there.
///
/// # Errors
///
/// A message naming the file, and the line, where it cannot be read or
/// says what is not a setting.
pub fn read(path: &Path) -> Result<Settings, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Settings::default());
        }
        Err(why) => {
            return Err(format!(
                "{}: the window settings cannot be read: {why}",
                path.display()
            ));
        }
    };
    settings_in(&text).map_err(|why| format!("{}{why}", path.display()))
}

/// Reads the settings from a file's text.
///
/// # Arguments
///
/// * `text` - The text.
///
/// # Returns
///
/// The settings: the defaults where the text says nothing but comments.
///
/// # Errors
///
/// A message beginning with the line, `:3: ...`, for the caller to put the
/// file's name before, saying what is wrong and what may be written.
pub fn settings_in(text: &str) -> Result<Settings, String> {
    // A file of nothing but comments and blank lines is YAML's null, which
    // says no setting, as a missing file does.
    let nothing = text.lines().all(|line| {
        let line = line.trim();
        line.is_empty() || line.starts_with('#')
    });
    if nothing {
        return Ok(Settings::default());
    }
    serde_norway::from_str(text).map_err(|why| {
        let at = why
            .location()
            .map_or(String::new(), |at| format!(":{}", at.line()));
        format!(
            "{at}: {why}. The window settings file may say only \
             \"theme: light\", \"theme: dark\" or \"theme: high_contrast\"; \
             put that right, or take the line out for the light theme"
        )
    })
}

/// Reads the person's settings, once, as the program starts, and keeps them
/// for [`theme`].
///
/// # Returns
///
/// The settings.
///
/// # Errors
///
/// A message naming the file and the line where the file says what is not
/// a setting, for the program to refuse to start with: a theme misspelled
/// is a person's mistake to be told of, not one to draw around.
pub fn load() -> Result<Settings, String> {
    let settings = match path() {
        Some(path) => read(&path)?,
        None => Settings::default(),
    };
    Ok(*LOADED.get_or_init(|| settings))
}

/// Reads the person's settings as a program starts, as [`load`] does, and
/// ends the program where they cannot be read, saying why on standard
/// error.
///
/// Before anything is opened, so that a mistake in the file is told before
/// a window appears in a theme nobody chose.
///
/// # Arguments
///
/// * `program` - The program's name, to begin the message with.
pub fn load_or_exit(program: &str) {
    if let Err(why) = load() {
        eprintln!("{program}: {why}");
        std::process::exit(2);
    }
}

/// The theme every window is drawn in: the one [`load`] read, or the light
/// theme where nothing was loaded, as in a test.
///
/// # Returns
///
/// The theme.
pub fn theme() -> Theme {
    LOADED.get().copied().unwrap_or_default().theme
}

/// Draws a window in the person's theme: sets its `Colors.theme` from
/// [`theme`].
///
/// A macro, since each program's windows are compiled in that program, and
/// each has `Colors` and `Theme` types of its own, from tcs-ui's
/// `colors.slint`: they must be in scope where it is used.
///
/// ```ignore
/// let window = MainWindow::new()?;
/// tcs_ui::themed!(window);
/// ```
#[macro_export]
macro_rules! themed {
    ($window:expr) => {{
        use slint::ComponentHandle as _;
        $window
            .global::<Colors>()
            .set_theme(match $crate::settings::theme() {
                $crate::settings::Theme::Light => Theme::Light,
                $crate::settings::Theme::Dark => Theme::Dark,
                $crate::settings::Theme::HighContrast => Theme::HighContrast,
            });
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each theme reads as it is written, and a file that says nothing is
    /// the light theme.
    #[test]
    fn each_theme_reads() {
        for (text, theme) in [
            ("theme: light\n", Theme::Light),
            ("theme: dark\n", Theme::Dark),
            ("theme: high_contrast\n", Theme::HighContrast),
            ("# nothing yet\n\n", Theme::Light),
            ("", Theme::Light),
            ("{}\n", Theme::Light),
        ] {
            assert_eq!(settings_in(text).expect(text).theme, theme, "{text}");
        }
    }

    /// A value that is not a theme, a key that is not a setting, and a key
    /// said twice are refused, each naming its line and saying what may be
    /// written.
    #[test]
    fn what_is_not_a_setting_is_refused_at_its_line() {
        for (text, line) in [
            ("theme: drak\n", ":1:"),
            ("# mine\ncolour: blue\n", ":2:"),
            // serde_norway names the line the mapping starts on for a key
            // said twice, which in this file of one mapping is its first.
            ("theme: dark\ntheme: light\n", ":1:"),
            ("theme: Dark\n", ":1:"),
            ("- theme: dark\n", ":1:"),
        ] {
            let why = settings_in(text).expect_err(text);
            assert!(why.starts_with(line), "{text}: {why}");
            assert!(why.contains("\"theme: high_contrast\""), "{why}");
        }
    }

    /// A file that is not there is the defaults; one that is, is read, and
    /// its mistakes are named with the file.
    #[test]
    fn a_missing_file_is_the_defaults() {
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("settings.yaml");
        assert_eq!(read(&path), Ok(Settings::default()));
        std::fs::write(&path, "theme: dark\n").expect("written");
        assert_eq!(read(&path).map(|s| s.theme), Ok(Theme::Dark));
        std::fs::write(&path, "theme: dusk\n").expect("written");
        let why = read(&path).expect_err("dusk is no theme");
        assert!(why.starts_with(&format!("{}:1:", path.display())), "{why}");
    }

    /// `XDG_CONFIG_HOME` is used where it is absolute, and `$HOME/.config`
    /// otherwise; with neither, there is no file.
    #[test]
    fn the_file_is_where_xdg_says() {
        let at = |xdg: Option<&str>, home: Option<&str>| {
            path_of(xdg.map(OsString::from), home.map(OsString::from))
        };
        assert_eq!(
            at(Some("/x"), Some("/h")),
            Some(PathBuf::from("/x/tcs/settings.yaml"))
        );
        assert_eq!(
            at(Some("x"), Some("/h")),
            Some(PathBuf::from("/h/.config/tcs/settings.yaml"))
        );
        assert_eq!(
            at(Some(""), Some("/h")),
            Some(PathBuf::from("/h/.config/tcs/settings.yaml"))
        );
        assert_eq!(at(None, None), None);
        assert_eq!(at(None, Some("")), None);
    }
}
