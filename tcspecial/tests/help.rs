//! `--help` says how tcspecial is run, rather than being taken for the name
//! of a configuration.

use tcsos::process::Command;

#[test]
fn help_says_how_it_is_run() {
    for flag in ["--help", "-h"] {
        let ran = Command::new(env!("CARGO_BIN_EXE_tcspecial"))
            .arg(flag)
            .output()
            .expect("tcspecial runs");
        assert!(ran.status.success(), "{flag}");
        let said = String::from_utf8_lossy(&ran.stdout);
        for option in [
            "simulate: none, some or all",
            "--no-memlock",
            "--allow-debug-build",
            "--quiet",
            "--types",
        ] {
            assert!(said.contains(option), "{flag}: {option}: {said}");
        }
    }
}

/// An option tcspecial does not take is refused by tcspecial, naming it,
/// rather than taken for the name of a configuration and handed to tcsload,
/// which would then say it is not an option tcsload takes.
#[test]
fn an_unknown_option_is_refused_by_name() {
    let ran = Command::new(env!("CARGO_BIN_EXE_tcspecial"))
        .arg("--version")
        .output()
        .expect("tcspecial runs");
    assert!(!ran.status.success());
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(
        said.contains("tcspecial: --version is not an option tcspecial takes"),
        "{said}"
    );
    assert!(said.contains("usage: tcspecial"), "{said}");
    assert!(!said.contains("tcsload"), "{said}");
}
