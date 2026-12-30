use std::process::{Command, Stdio};

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_omarchy-launch-screensaver"))
}

#[test]
fn help_describes_native_rust_contract() {
    let output = binary().arg("--help").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("Rust + Wayland + ttfx"));
    assert!(stdout.contains("No terminal, Qt, C++, or ttfx child"));
}

#[test]
fn seeded_headless_render_has_content() {
    let output = binary()
        .args([
            "--headless",
            "--frames",
            "80",
            "--effect",
            "print",
            "--cols",
            "40",
            "--rows",
            "12",
            "--seed",
            "1",
            "--input",
            "assets/screensaver.txt",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("frames=80 cells=40x12"));
    assert!(stdout.contains("backend=rust"));
    assert!(!stdout.contains("non_space=0"));
}

#[test]
fn headless_render_survives_closed_standard_streams() {
    let status = binary()
        .args([
            "--headless",
            "--frames",
            "10",
            "--effect",
            "print",
            "--cols",
            "40",
            "--rows",
            "12",
            "--seed",
            "1",
            "--input",
            "assets/screensaver.txt",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn invalid_argument_returns_usage_error() {
    let output = binary().arg("--not-an-option").output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown arg --not-an-option"));
}

fn non_space_after_print(effect_args: &str) -> usize {
    let output = binary()
        .args([
            "--headless",
            "--frames",
            "30",
            "--effect",
            "print",
            "--cols",
            "40",
            "--rows",
            "12",
            "--seed",
            "1",
            "--input",
            "assets/screensaver.txt",
            "--effect-args",
            effect_args,
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    stdout
        .split_whitespace()
        .find_map(|field| field.strip_prefix("non_space="))
        .expect("non_space in headless report")
        .parse()
        .unwrap()
}

#[test]
fn effect_args_reach_the_effect() {
    let slow = non_space_after_print("--print-speed 1");
    let fast = non_space_after_print("--print-speed 10");
    assert!(
        fast > slow,
        "--print-speed 10 printed {fast} cells, --print-speed 1 printed {slow}"
    );
}

#[test]
fn unknown_effect_arg_fails_with_ttfx_message() {
    let output = binary()
        .args([
            "--headless",
            "--frames",
            "1",
            "--effect",
            "print",
            "--effect-args",
            "--bogus 1",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("invalid --effect-args for 'print'"), "{stderr}");
    assert!(stderr.contains("unexpected argument '--bogus'"), "{stderr}");
}
