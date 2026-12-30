//! Checks how long macOS keeps an arrangement.
//!
//! **The example changes the size of the main display several times.** It runs only
//! with the argument in [`PERMISSION`]. Run it on a virtual machine. The workflow
//! `display-check.yml` does so for each change of this crate.
//!
//! macOS connects an arrangement to a process. Each step is therefore a process of
//! its own, and another process reads the result.

use std::{
    env,
    error::Error,
    process::{Command, ExitStatus},
    thread,
    time::{Duration, Instant},
};

use narabe_core::{Display, Layout};
use narabe_macos::{Lifetime, arrange, displays, restore_permanent_arrangement};
use objc2_core_foundation::{CFRunLoop, kCFRunLoopDefaultMode};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const PERMISSION: &str = "--change-the-displays";
/// The time that macOS gets for a change.
const PATIENCE: Duration = Duration::from_secs(10);
/// The time in which macOS must not return to another arrangement.
const STABLE_TIME: Duration = Duration::from_secs(3);
/// Other sizes are too small for the menus of macOS.
const MINIMUM_WIDTH: u32 = 800;

fn main() -> Result<()> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        [PERMISSION] => check(),
        [PERMISSION, "size"] => {
            println!("{}", size()?);
            Ok(())
        }
        [PERMISSION, "try", size, end] => try_size(size, end),
        _ => Err(format!("The example changes the main display. Pass {PERMISSION}").into()),
    }
}

/// Runs all steps, and returns to the first size.
fn check() -> Result<()> {
    let display = main_display()?;
    let first = display.placement.mode.size.to_string();
    let mut sizes: Vec<String> = display
        .modes
        .iter()
        .filter(|mode| mode.key.size.width >= MINIMUM_WIDTH)
        .map(|mode| mode.key.size.to_string())
        .collect();
    sizes.dedup();
    println!("Sizes: {}", sizes.join(", "));
    let other = sizes
        .into_iter()
        .find(|size| *size != first)
        .ok_or("The display has only one size")?;
    println!("First size: {first}, other size: {other}\n");

    step("A trial ends when the app quits", &other, "quit", &first)?;
    step("A trial ends when the app crashes", &other, "crash", &first)?;
    step("macOS restores the arrangement", &other, "restore", &first)?;
    step("Keep makes a trial permanent", &other, "keep", &other)?;
    step("A trial returns to the kept size", &first, "quit", &other)?;
    step("Keep returns to the first size", &first, "keep", &first)?;
    println!("\nAll steps succeeded");
    Ok(())
}

/// Tries a size in another process, and compares the size after its end.
fn step(name: &str, size: &str, end: &str, expected: &str) -> Result<()> {
    let status = run(&["try", size, end])?;
    if !status.success() && end != "crash" {
        return Err(format!("{name}: the process failed with {status}").into());
    }
    let start = Instant::now();
    while read_size()? != expected {
        if start.elapsed() > PATIENCE {
            return Err(format!("{name}: expected {expected}, found {}", read_size()?).into());
        }
        thread::sleep(Duration::from_millis(100));
    }
    let time = start.elapsed();
    thread::sleep(STABLE_TIME);
    let size = read_size()?;
    if size != expected {
        return Err(format!("{name}: {expected} changed to {size} later").into());
    }
    println!("ok: {name} ({} ms)", time.as_millis());
    Ok(())
}

fn run(arguments: &[&str]) -> Result<ExitStatus> {
    let program = env::current_exe()?;
    Ok(Command::new(program)
        .arg(PERMISSION)
        .args(arguments)
        .status()?)
}

/// Reads the size in a new process, because a process can keep earlier values.
fn read_size() -> Result<String> {
    let output = Command::new(env::current_exe()?)
        .args([PERMISSION, "size"])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

/// Shows the size like a trial in the app, and ends in one of four ways.
fn try_size(size: &str, end: &str) -> Result<()> {
    let connected = displays()?;
    let display = main_display()?;
    let first = display.placement.mode.size.to_string();
    let mode = display
        .modes
        .iter()
        .find(|mode| mode.key.size.to_string() == size)
        .ok_or("The display does not offer the size")?;
    let mut layout = Layout::of(&connected);
    layout.set_mode(&display.key, mode.key);
    arrange(&layout, &connected, Lifetime::UntilQuit)?;
    wait_for(size)?;
    match end {
        "quit" => Ok(()),
        "crash" => std::process::abort(),
        "restore" => {
            restore_permanent_arrangement();
            let time = wait_for(&first)?;
            println!(
                "    The new values were available after {} ms",
                time.as_millis()
            );
            Ok(())
        }
        "keep" => {
            let connected = displays()?;
            arrange(&Layout::of(&connected), &connected, Lifetime::Permanent)?;
            wait_for(size)?;
            Ok(())
        }
        _ => Err("The end is quit, crash, restore, or keep".into()),
    }
}

/// Waits until this process reads the size. Returns the time.
fn wait_for(expected: &str) -> Result<Duration> {
    let start = Instant::now();
    loop {
        let size = size()?;
        if size == expected {
            return Ok(start.elapsed());
        }
        if start.elapsed() > PATIENCE {
            return Err(format!("Expected {expected}, found {size}").into());
        }
        // macOS reports the changes to the run loop.
        // SAFETY: The value is a constant of Core Foundation.
        let mode = unsafe { kCFRunLoopDefaultMode };
        CFRunLoop::run_in_mode(mode, 0.05, false);
    }
}

fn size() -> Result<String> {
    Ok(main_display()?.placement.mode.size.to_string())
}

fn main_display() -> Result<Display> {
    let display = displays()?.into_iter().next();
    display.ok_or_else(|| "No display is connected".into())
}
