//! The window is just large enough for what it holds, and a border.
//!
//! Its size is measured from what it shows rather than stated, because the
//! text is whatever size the one window font makes it: 460 pixels held the
//! panel at ten-pixel type and cut a beacon's message off at twelve points.

use i_slint_backend_testing::ElementHandle;
use slint::ComponentHandle;

use beacon_example::WatchWindow;

/// What a beacon says, at the length tcspecial says it: the build, the
/// configuration's version and a thirty-two-byte digest.
const A_BEACON: &str = "tcspecial v0.1.0 sha256 \
    e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// The window's contents reach to within one border of its right and bottom
/// edges: no less, which would cut them off, and no more, which would be a
/// window larger than it need be.
///
/// # Arguments
///
/// * `window` - The window, shown.
/// * `what`   - What the window has in it, to say in a failure.
///
/// # Panics
///
/// The window has no panel or button, or does not fit them to within a
/// pixel.
fn fits_exactly(window: &WatchWindow, what: &str) {
    let border = window.get_border();
    let panel = ElementHandle::find_by_element_id(window, "WatchWindow::panel")
        .next()
        .expect("the window has the panel");
    let button = ElementHandle::find_by_element_id(
        window,
        "WatchWindow::tcspecial-button",
    )
    .next()
    .expect("the window has the button");

    let right = panel.absolute_position().x + panel.size().width;
    let bottom = button.absolute_position().y + button.size().height;
    let (width, height) =
        (window.get_window_width(), window.get_window_height());
    assert!(
        (width - border - right).abs() <= 1.0,
        "{what}: the panel ends at {right} in a window {width} wide, \
         border {border}"
    );
    assert!(
        (height - border - bottom).abs() <= 1.0,
        "{what}: the button ends at {bottom} in a window {height} tall, \
         border {border}"
    );
    assert_eq!(
        panel.absolute_position().x,
        border,
        "{what}: the border on the left"
    );
    assert_eq!(
        panel.absolute_position().y,
        window.get_above_panel(),
        "{what}: the border and the powered-by line on top"
    );
}

#[test]
fn the_window_is_just_large_enough_for_what_it_holds() {
    use beacon_example::{prepare, widest_messages};

    i_slint_backend_testing::init_no_event_loop();

    let window = WatchWindow::new().expect("the window opens");
    prepare(&window);
    window.show().expect("it is shown");
    assert!(window.get_border() > 0.0, "there is a border");

    // Before any beacon, already as wide as a beacon's message wants.
    fits_exactly(&window, "before any beacon");
    let before = window.get_window_width();

    // And a message of any of those shapes arriving changes nothing: the
    // window opened at the width it keeps.
    for message in widest_messages() {
        window.set_last_message(message.as_str().into());
        assert_eq!(
            window.get_window_width(),
            before,
            "the window grew when {message:?} arrived"
        );
        fits_exactly(&window, &format!("with {message:?}"));
    }
}

/// The widest messages are the widest a beacon can say: the largest version,
/// every hex digit, the longer flight check's words, the memory and status
/// flags', the restart flag's words that every run's first beacons carry,
/// and what the panel says before any beacon.
#[test]
fn the_widest_messages_are_the_widest_a_beacon_says() {
    use beacon_example::widest_messages;
    use tcsmoc::beacon::{
        ASK_STATUS_SAID, NO_BEACON_MESSAGE, RESTART_FLAG_SAID, UNLOCKED_SAID,
    };

    let messages = widest_messages();
    assert_eq!(messages.len(), 17);
    assert!(messages.contains(&NO_BEACON_MESSAGE.to_string()));
    for digit in "0123456789abcdef".chars() {
        let digest: String = std::iter::repeat_n(digit, 64).collect();
        let message = format!(
            "tcspecial v255.255.255 sha256 {digest}, FLIGHT{UNLOCKED_SAID}\
                 {ASK_STATUS_SAID}{RESTART_FLAG_SAID}"
        );
        assert!(messages.contains(&message), "no {message:?}");
    }
}

/// The button is as wide as the longer of its two labels, and not as the
/// window: the same width whichever it says, so that pressing it does not
/// move its edge.
#[test]
fn the_button_is_as_wide_as_its_longer_label() {
    use std::cell::RefCell;
    use std::rc::Rc;

    use beacon_example::{wire, Vehicle};

    i_slint_backend_testing::init_no_event_loop();
    let window = WatchWindow::new().expect("the window opens");
    window.show().expect("it is shown");
    let vehicle = Rc::new(RefCell::new(Vehicle::new("sleep", &["1000"])));
    wire(&window, Rc::clone(&vehicle));

    // With a beacon's message showing, which is what the window is as wide
    // as once the vehicle is heard from.
    window.set_last_message(A_BEACON.into());

    let needs = window.get_button_needs();
    let width = window.get_button_width();
    assert_eq!(
        width, needs,
        "the button is not the width of its longer label"
    );
    assert!(
        width < window.get_window_width() / 2.0,
        "the button is {width} wide in a window {} wide",
        window.get_window_width()
    );

    // And centred across the window: as much room on its left as on its
    // right, to within a pixel of rounding.
    let button = ElementHandle::find_by_element_id(
        &window,
        "WatchWindow::tcspecial-button",
    )
    .next()
    .expect("the window has the button");
    let left = button.absolute_position().x;
    let right = window.get_window_width() - (left + button.size().width);
    assert!(
        (left - right).abs() <= 1.0,
        "the button has {left} to its left and {right} to its right"
    );

    // Pressed, it says the other thing, at the same width.
    ElementHandle::find_by_element_id(&window, "WatchWindow::tcspecial-button")
        .next()
        .expect("the window has the button")
        .invoke_accessible_default_action();
    assert_eq!(window.get_tcspecial_label(), beacon_example::STOP);
    assert_eq!(window.get_button_width(), width);
    vehicle.borrow_mut().stop().expect("it stops");
}
