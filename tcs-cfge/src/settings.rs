//! What tcs-cfge remembers between sessions, and writing it down.
//!
//! What the settings are and how the file is read are tcs-diagram's, which
//! tcspecial's visual window reads the same file with -- see
//! `tcs_diagram::settings` -- and they are all here under the names they
//! had. What is the editor's alone is the writing: making the directory, and
//! the file, the first time and every time something is moved.

pub use tcs_diagram::settings::*;

/// The directory the editor keeps its own files in, made if it is not there.
///
/// Made on the way in rather than on the first write, so that somebody who
/// wants to look at the file or put one there finds the directory waiting.
///
/// # Returns
///
/// The directory, or `None` if there is no home directory or the directory
/// cannot be made, which is reported on standard error.
pub fn directory() -> Option<std::path::PathBuf> {
    let directory = home()?;
    if let Err(why) = std::fs::create_dir_all(&directory) {
        eprintln!(
            "tcs-cfge: {} cannot be made, so settings will not be kept: {why}",
            directory.display()
        );
        return None;
    }
    Some(directory)
}

/// Reads the settings, or the defaults.
///
/// A file that is not there yet is written, with the defaults in it. So the
/// first run leaves a settings file whose comments say what may be put in it,
/// which is a better answer to "where do I set this" than an empty directory
/// and a manual. See [`read`] for what is read.
///
/// # Returns
///
/// The settings read, or the defaults where the file is missing or does not
/// say.
pub fn load() -> Settings {
    directory();
    let found = read();
    if found.missing {
        save(found.settings);
    }
    found.settings
}

/// Writes the settings.
///
/// Atomically, with the same writer the configuration is written with: a
/// settings file half replaced by a crash would be a file the next session
/// complains about, and the complaint would be the editor's own doing.
///
/// # Arguments
///
/// * `settings` - The settings to write. The pane shares are evened out with
///                `shares` before they are written.
pub fn save(settings: Settings) {
    if directory().is_none() {
        return;
    }
    let Some(path) = path() else {
        return;
    };
    let (gateway_percent, vehicle_percent) =
        shares(settings.gateway_percent, settings.vehicle_percent);
    let (list_gateway_percent, list_vehicle_percent, list_physical_percent) =
        list_shares(
            settings.list_gateway_percent,
            settings.list_vehicle_percent,
            settings.list_physical_percent,
        );
    let kept = Settings {
        gateway_percent,
        vehicle_percent,
        list_gateway_percent,
        list_vehicle_percent,
        physical_percent: settings.physical_percent.clamp(LEAST, MOST),
        list_physical_percent,
        autosave: settings.autosave,
    };
    if let Err(why) =
        crate::save::write_atomically(&path, written(&kept).as_bytes())
    {
        eprintln!("tcs-cfge: {} cannot be written: {why}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings live under the home directory, in their own place.
    #[test]
    fn the_settings_are_in_a_directory_of_their_own() {
        let where_ = tempfile::tempdir().expect("a directory");
        // One process, one HOME: this is the only test that changes it, and
        // it puts it back.
        let was = std::env::var_os("HOME");
        std::env::set_var("HOME", where_.path());

        let path = path().expect("a settings path");
        assert_eq!(path, where_.path().join(".tcs/tcs-cfge/preferences.xml"));
        // Made on the way in, before anything is written.
        directory();
        assert!(
            tcsos::fs::is_dir(where_.path().join(".tcs/tcs-cfge")),
            "the directory should be made automatically"
        );

        // And the first read leaves a file behind, with the defaults in it:
        // an empty directory is a worse answer to "where do I set this" than
        // a file whose comments say.
        assert!(!tcsos::fs::path_exists(&path));
        assert_eq!(load(), Settings::default());
        assert!(
            tcsos::fs::path_exists(&path),
            "the settings file should be created"
        );
        assert_eq!(load(), Settings::default());

        // And a round trip through the file itself.
        save(Settings {
            gateway_percent: 20,
            vehicle_percent: 40,
            list_gateway_percent: 15,
            list_vehicle_percent: 45,
            ..Settings::default()
        });
        assert_eq!(load().gateway_percent, 20);
        assert_eq!(load().vehicle_percent, 40);

        // A file nobody can make sense of leaves the defaults standing.
        std::fs::write(&path, "not xml at all").expect("a file");
        assert_eq!(load(), Settings::default());

        match was {
            Some(was) => std::env::set_var("HOME", was),
            None => std::env::remove_var("HOME"),
        }
    }
}
