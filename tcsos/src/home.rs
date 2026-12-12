//! The person's own TCS directory: `~/.tcs`, where every TCS window keeps
//! what it remembers for the person running it.
//!
//! One directory for all of them, rather than the XDG Base Directory
//! Specification's several (`~/.config`, `~/.local/state`), so that what
//! TCS keeps of a person's is in one place to find, back up or clear: the
//! older dot-directory convention of `~/.ssh` and `~/.mozilla`. It holds
//! only directories, each named after the program or library whose
//! settings files it holds: `tcs-ui/` for what every window shares, such
//! as the theme, `tcs-cfge/` for the editor's own, and so on.
//!
//! Stated here, once, for every program that reads or writes there. Built
//! on [`crate::env`], so that in a page it is the page's own `HOME`.

use std::ffi::OsString;
use std::path::PathBuf;

/// The directory's name, in the person's home directory.
pub const DIRECTORY: &str = ".tcs";

/// The directory a program's or a library's settings files are kept in,
/// from the environment; found, not made.
///
/// # Arguments
///
/// * `owner` - The program's or library's name, such as `tcs-cfge`.
///
/// # Returns
///
/// `$HOME/.tcs/<owner>`, or `None` where `HOME` is unset or empty.
pub fn settings_of(owner: &str) -> Option<PathBuf> {
    Some(directory()?.join(owner))
}

/// The person's TCS directory, from the environment; found, not made.
///
/// # Returns
///
/// `$HOME/.tcs`, or `None` where `HOME` is unset or empty.
pub fn directory() -> Option<PathBuf> {
    directory_of(crate::env::var_os("HOME"))
}

/// The person's TCS directory, from the value of `HOME`.
///
/// Apart from [`directory`] so that it can be checked without setting the
/// environment, which is the process's.
///
/// # Arguments
///
/// * `home` - The value of `HOME`, if it is set.
///
/// # Returns
///
/// `<home>/.tcs`, or `None` where `home` is unset or empty.
pub fn directory_of(home: Option<OsString>) -> Option<PathBuf> {
    let home = home.filter(|home| !home.is_empty())?;
    Some(PathBuf::from(home).join(DIRECTORY))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The directory is `.tcs` in the home directory, and there is none
    /// without one.
    #[test]
    fn the_directory_is_dot_tcs_in_the_home_directory() {
        assert_eq!(
            directory_of(Some("/home/someone".into())),
            Some(PathBuf::from("/home/someone/.tcs"))
        );
        assert_eq!(directory_of(Some("".into())), None);
        assert_eq!(directory_of(None), None);
    }
}
