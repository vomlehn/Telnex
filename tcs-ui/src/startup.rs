//! The window tcs-moc and tcs-sim show what they found as they started in,
//! before their main window: one window, shown by one function, for both.
//!
//! The markup is `startup.slint` beside tcs-verify, whose report it shows,
//! and is compiled here, so that the two programs share the code that shows
//! it as well as the markup. Each had a copy of [`present`] of its own once,
//! and a fix made to one of them was a fix the other still lacked.

use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};
use tcs_verify::startup::Startup;

/// The window and its line, compiled from tcs-verify's `startup.slint`.
#[allow(missing_docs)]
mod generated {
    slint::include_modules!();
}

use generated::{Colors, Theme};
#[doc(hidden)]
pub use generated::{StartupLine, StartupWindow};

/// Says what was found as a program started, on stderr and in a window of
/// its own, and waits for the window to be closed.
///
/// Before the main window is shown, so that nobody works in it for a
/// configuration with something wrong with it without having been told --
/// and on stderr as well, for a run from a terminal and for one with no
/// display to open a window on.
///
/// # Arguments
///
/// * `program` - The program's name, for the title, the heading and
///               stderr: `tcs-moc` or `tcs-sim`.
/// * `startup` - What was found: each problem and remark, and whether any
///               of it stops the program.
/// * `shown`   - Given the window once it is made and before it runs: where
///               the program keeps it to close on a stop, as tcs-moc does.
pub fn present(
    program: &'static str,
    startup: &Startup,
    shown: impl FnOnce(&StartupWindow) + Send + 'static,
) {
    startup.eprint(program);

    let fatal = startup.fatal();
    let heading = if fatal {
        "Something is wrong with the configuration."
    } else {
        "Something about the configuration is worth knowing."
    };
    let everything = startup.copied(heading);
    let lines: Vec<(bool, String)> = startup.lines().to_vec();
    crate::windows::on_window_thread(move |closed| {
        let window = match StartupWindow::new() {
            Ok(window) => window,
            Err(e) => {
                eprintln!(
                    "{program}: what was found cannot be shown in a \
                     window: {e}"
                );
                return;
            }
        };
        let lines: Vec<StartupLine> = lines
            .into_iter()
            .map(|(error, text)| StartupLine {
                text: text.into(),
                error,
            })
            .collect();
        crate::themed!(window);
        window.set_program(program.into());
        window.set_heading(heading.into());
        window.set_everything(everything.into());
        window.set_fatal(fatal);
        window.set_lines(ModelRc::from(Rc::new(VecModel::from(lines))));
        {
            let weak = window.as_weak();
            window.on_acknowledged(move || {
                if let Some(window) = weak.upgrade() {
                    let _ = crate::windows::hide(&window);
                }
            });
        }
        shown(&window);
        // Runs until it is closed, by its button or by the window manager:
        // either is the person having read it.
        if let Err(e) = crate::windows::run(window, (), closed) {
            eprintln!(
                "{program}: what was found cannot be shown in a window: {e}"
            );
        }
    });
}
