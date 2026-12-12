//! Every window takes its default type size from `ui/fonts.slint`.
//!
//! The windows are in several crates, and each says its default-font-size
//! itself, so a window added without it would be set in Slint's own default
//! and look like it belonged to another program. Read from the files rather
//! than from a list here, so that a new window is held to it without anyone
//! naming it; and the Python windows' figure is held to the same one.
//!
//! But for one window, by request: tcs-sim's, which sets its type two points
//! smaller, in `tcs-sim/ui/sim-fonts.slint`'s `SimFonts`, so that its device
//! panels and the lander's pane fit a screen beside the lander example's MOC
//! window, whose labels are two points smaller for the same reason.

/// Whether a `.slint` file is tcs-sim's, whose window may be set in
/// `SimFonts` rather than `Fonts`: see the module comment.
///
/// # Arguments
///
/// * `file` - The file.
///
/// # Returns
///
/// True for a file of tcs-sim's own windows.
fn is_tcs_sims(file: &Path) -> bool {
    file.components().any(|part| part.as_os_str() == "tcs-sim")
}

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Finds every `.slint` file under a directory, but for build output and
/// hidden directories.
///
/// # Arguments
///
/// * `dir`   - The directory to search, recursively.
/// * `above` - The directories `dir` is in, each as it really is.
/// * `found` - Where each file's path is added.
///
/// # Panics
///
/// If a directory or one of its entries cannot be read, or `dir` leads
/// back, through a link, to a directory it is in: a loop.
fn slint_files(dir: &Path, above: &mut Vec<PathBuf>, found: &mut Vec<PathBuf>) {
    let real = tcsos::fs::canonicalize(dir).expect("a directory");
    assert!(
        !above.contains(&real),
        "{}: a loop, back to {}",
        dir.display(),
        real.display()
    );
    above.push(real);
    for entry in tcsos::fs::read_dir(dir).expect("a directory") {
        let path = entry.expect("an entry").path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if tcsos::fs::is_dir(&path) {
            if name != "target" && !name.starts_with('.') {
                slint_files(&path, above, found);
            }
        } else if name.ends_with(".slint") {
            found.push(path);
        }
    }
    above.pop();
}

#[test]
fn every_window_is_set_in_the_one_default_size() {
    let mut files = Vec::new();
    slint_files(&root(), &mut Vec::new(), &mut files);

    let mut windows = 0;
    for file in &files {
        let text = tcsos::fs::read_to_string(file).expect("it reads");
        let lines: Vec<&str> = text.lines().collect();
        for (at, line) in lines.iter().enumerate() {
            if line.contains(" inherits Window {") {
                windows += 1;
                let next = lines.get(at + 1).map(|next| next.trim());
                let theirs = is_tcs_sims(file)
                    && next == Some("default-font-size: SimFonts.window;");
                assert!(
                    theirs || next == Some("default-font-size: Fonts.window;"),
                    "{}:{}: a window that is not set in Fonts.window",
                    file.display(),
                    at + 1
                );
            }
        }
    }
    // At least one, so that a walk that went wrong and found nothing
    // fails rather than passing; not a count, which would change with
    // every window added or taken away.
    assert!(windows > 0, "no windows were found");
}

#[test]
fn the_python_windows_use_the_same_size() {
    let slint = tcsos::fs::read_to_string(root().join("tcs-ui/ui/fonts.slint"))
        .expect("it reads");
    let python =
        tcsos::fs::read_to_string(root().join("tcs-ui/python/tcs_ui/fonts.py"))
            .expect("it reads");

    let points = slint
        .lines()
        .find_map(|line| {
            line.trim().strip_prefix("out property <length> window: ")
        })
        .and_then(|rest| rest.strip_suffix("pt;"))
        .expect("fonts.slint states the size in points");
    assert_eq!(points, "12");
    assert!(
        python
            .lines()
            .any(|line| line == format!("POINTS = {points}")),
        "tcs-ui/python/tcs_ui/fonts.py does not say POINTS = {points}"
    );
}

/// Every text box and every button is set in the one size too: it either
/// names no size, and so takes the window's, or names `Fonts.window`.
///
/// A box or a button with a size of its own was how they came to be smaller
/// than the text around them -- tcs-moc's attribute fields were 11 pixels --
/// so a size is allowed only if it is the one size.
#[test]
fn every_text_box_and_button_is_set_in_the_one_size() {
    let mut files = Vec::new();
    slint_files(&root(), &mut Vec::new(), &mut files);

    let mut checked = 0;
    for file in &files {
        let text = tcsos::fs::read_to_string(file).expect("it reads");
        let lines: Vec<&str> = text.lines().collect();
        for (at, line) in lines.iter().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let opens = ["Button {", "Field {", "LineEdit {", "TextEdit {"]
                .iter()
                .any(|widget| {
                    code.trim_start().starts_with(widget)
                        || code.contains(&format!(":= {widget}"))
                });
            if !opens {
                continue;
            }
            checked += 1;
            // The widget's own block, to its closing brace.
            let mut depth = 0i32;
            for (offset, inner) in lines[at..].iter().enumerate() {
                let inner = inner.split("//").next().unwrap_or("");
                if depth == 1 {
                    if let Some(size) = inner.trim().strip_prefix("font-size:")
                    {
                        assert_eq!(
                            size.trim(),
                            "Fonts.window;",
                            "{}:{}: a text box or button set in a size of \
                             its own",
                            file.display(),
                            at + offset + 1
                        );
                    }
                }
                depth += inner.matches('{').count() as i32;
                depth -= inner.matches('}').count() as i32;
                if depth <= 0 && offset > 0 {
                    break;
                }
                if depth <= 0 && inner.contains('}') {
                    break;
                }
            }
        }
    }
    assert!(
        checked >= 20,
        "only {checked} text boxes and buttons were found"
    );
}

/// What a size written in a `.slint` file comes to, in points, where it is a
/// length written out: `16px` or `12pt`.
///
/// # Arguments
///
/// * `size` - The size as written, a number followed by `px` or `pt`.
///
/// # Returns
///
/// The size in points, or `None` where it is not a length written out,
/// such as `Fonts.window`.
fn points(size: &str) -> Option<f32> {
    if let Some(px) = size.strip_suffix("px") {
        // Slint's logical pixel is a 96th of an inch, a point a 72nd.
        return px.trim().parse::<f32>().ok().map(|px| px * 72.0 / 96.0);
    }
    size.strip_suffix("pt")?.trim().parse().ok()
}

/// No text in any window is set smaller than the one size.
///
/// Every `font-size` in every `.slint` file is `Fonts.window`, a length of
/// at least that, or one of tcs-cfge's `Type` names -- whose definitions are
/// held to the same rule here. The exceptions are a node's two labels on
/// the canvas: its name, whose size is one of the ways node types are told
/// apart, and its type, written between two terminals where there is less
/// room than the window's size needs (see `tcs-diagram/src/style.rs`,
/// `TYPE_SIZE`). And the "Powered by TCSpecial" line, `ui/powered.slint`,
/// which was asked for small: it says where a window comes from, not
/// anything about the vehicle. And a field's hint, `ui/field.slint`, which
/// is set in the field's own size, so that it is the size of what is typed
/// in its place. And the Python windows are held to it too:
/// a font they name with a size names the size from `tcs_ui.fonts`.
#[test]
fn no_text_is_set_smaller_than_the_one_size() {
    let mut files = Vec::new();
    slint_files(&root(), &mut Vec::new(), &mut files);

    for file in &files {
        let text = tcsos::fs::read_to_string(file).expect("it reads");
        for (at, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("").trim();
            // A Type definition, `small: Fonts.window;`, and every use.
            let size = if let Some(size) = code.strip_prefix("font-size:") {
                size
            } else if let Some(rest) =
                code.strip_prefix("out property <length> ")
            {
                match rest.split_once(':') {
                    Some((name, size))
                        if ["small", "body", "strong", "title"]
                            .contains(&name) =>
                    {
                        size
                    }
                    _ => continue,
                }
            } else {
                continue;
            };
            let size = size.trim().trim_end_matches(';').trim();
            let allowed = size == "Fonts.window"
                || (is_tcs_sims(file)
                    && ["SimFonts.window", "SimFonts.heading"].contains(&size))
                || size.starts_with("Type.")
                || size == "node.label-size"
                || size == "node.type-size"
                || (file.ends_with("tcs-ui/ui/powered.slint") && size == "9pt")
                || (file.ends_with("tcs-ui/ui/field.slint")
                    && size == "root.font-size")
                || points(size).is_some_and(|pt| pt >= 12.0);
            assert!(
                allowed,
                "{}:{}: text set in {size}, smaller than 12 points",
                file.display(),
                at + 1
            );
        }
    }

    for python in [
        "tcs-ui/python/tcs_ui/beacon_panel.py",
        "examples/ping/ping_gateway.py",
    ] {
        let text =
            tcsos::fs::read_to_string(root().join(python)).expect("it reads");
        for (at, line) in text.lines().enumerate() {
            if let Some(font) = line.split("font=(").nth(1) {
                let size = font.split(',').nth(1).unwrap_or("").trim();
                assert!(
                    size.starts_with("fonts.POINTS"),
                    "{python}:{}: a font named with a size other than \
                     fonts.POINTS",
                    at + 1
                );
            }
        }
        assert!(!text.contains(", 9)"), "{python}: a nine-point font");
    }
}

/// No window draws a hint in Slint's own placeholder grey.
///
/// Slint's LineEdit sets its `placeholder-text` at about 5.7 to 1 on
/// white, which no setting reaches, under the 7 to 1 the high contrast
/// theme holds words to; `ui/field.slint`'s Field draws a hint in the
/// theme's colour instead. Here with the type sizes because both are what
/// a window's words are set in, and read from the files for the same
/// reason: a window added later is held to it without being named.
#[test]
fn no_hint_is_drawn_in_slints_own_grey() {
    let mut files = Vec::new();
    slint_files(&root(), &mut Vec::new(), &mut files);

    for file in &files {
        let text = tcsos::fs::read_to_string(file).expect("it reads");
        for (at, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("").trim();
            // Field's own, which it empties.
            if file.ends_with("tcs-ui/ui/field.slint")
                && code == "placeholder-text: \"\";"
            {
                continue;
            }
            assert!(
                !code.starts_with("placeholder-text:"),
                "{}:{}: a hint in Slint's placeholder grey; use tcs-ui's \
                 Field (ui/field.slint) and give it as `hint:`",
                file.display(),
                at + 1
            );
        }
    }
}

/// Everything a person types in or presses has an edge that high contrast
/// draws black.
///
/// Slint's own edges stand about 1.1 to 1 from a white window, which no
/// setting reaches. tcs-ui wraps each of those widgets with an `Edge` over
/// it (`ui/edge.slint`), so no window imports Slint's own; a TextEdit, of
/// several lines, is given an Edge where it is, so a file has as many of the
/// one as of the other. Read from the files, so that a window added later is
/// held to it without being named.
#[test]
fn everything_typed_in_or_pressed_has_the_themes_edge() {
    // Slint's widget, and the file of tcs-ui's that wraps it.
    const WRAPPED: [(&str, &str); 3] = [
        ("Button", "button.slint"),
        ("ComboBox", "combobox.slint"),
        ("LineEdit", "field.slint"),
    ];

    let mut files = Vec::new();
    slint_files(&root(), &mut Vec::new(), &mut files);

    let mut wrapped = 0;
    for file in &files {
        let text = tcsos::fs::read_to_string(file).expect("it reads");
        let code: String = text
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");

        // What it imports from Slint's widgets, however the import is laid
        // out and whatever name it is given here.
        for statement in code.split(';') {
            let Some((names, _)) = statement
                .split_once("import")
                .filter(|(_, rest)| rest.contains("\"std-widgets.slint\""))
                .and_then(|(_, rest)| rest.split_once('}'))
            else {
                continue;
            };
            for name in names.trim().trim_start_matches('{').split(',') {
                let name = name.split_whitespace().next().unwrap_or("");
                let Some((_, wrapper)) =
                    WRAPPED.iter().find(|(widget, _)| *widget == name)
                else {
                    continue;
                };
                if file.ends_with(format!("tcs-ui/ui/{wrapper}")) {
                    wrapped += 1;
                    continue;
                }
                panic!(
                    "{}: imports Slint's own {name}, whose edge high \
                     contrast cannot blacken; use tcs-ui's \
                     (ui/{wrapper})",
                    file.display()
                );
            }
        }

        // A widget made, as `Widget {` or `name := Widget {`: the word
        // before the brace, whole.
        let made = |widget: &str| {
            code.lines()
                .filter_map(|line| line.trim_end().strip_suffix('{'))
                .filter(|line| line.split_whitespace().last() == Some(widget))
                .count()
        };
        if made("TextEdit") > 0 {
            assert_eq!(
                made("TextEdit"),
                made("Edge"),
                "{}: give each TextEdit an Edge (tcs-ui's ui/edge.slint) \
                 over it",
                file.display()
            );
        }
    }
    assert_eq!(wrapped, WRAPPED.len(), "each wrapper wraps Slint's own");
}
