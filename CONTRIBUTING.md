# Contribute to Narabe

This document is for Rust developers who want to change Narabe.

## Build from source

You need [rustup](https://rustup.rs) and the Xcode Command Line Tools.
`rust-toolchain.toml` selects the Rust version.

| Task | Command |
| --- | --- |
| Run the app | `cargo run --release` |
| Build `target/bundle/Narabe.app` | `script/bundle` |
| Run the tests | `cargo test --workspace` |
| Run the linter | `cargo clippy --workspace --all-targets --all-features` |
| Check the format | `cargo fmt --all --check` |
| Render the images of the documentation | `cargo run --release --example screenshots --features fixtures -- docs/images` |
| Print the displays of your Mac, their sizes, and their brightness | `cargo run --release --package narabe_macos --example list_displays` |
| Change the size of the main display several times, and check how long macOS keeps it | `cargo run --package narabe_macos --example check_arrangement -- --change-the-displays` |

A build on your own Mac needs no approval.
If the build fails with `xcrun: error: invalid active developer path`, run `xcode-select --install`.

With `cargo run`, the app has no bundle. These parts work only in `target/bundle/Narabe.app`:

- The setting **Start at login**
- The addresses that start with `narabe://`
- The check that only one instance runs. You can therefore run your build next to the installed app.

The example `check_arrangement` changes your display. Run it on a virtual machine, or let the workflow `display-check.yml` run it for your pull request.

The terminal shows only errors by default. To see warnings also, set the environment variable `RUST_LOG=warn`.
With `RUST_LOG=info`, you also see which displays do not answer over DDC/CI.

The example `screenshots` renders more states if you add `--all` after the directory. Use another directory for them, because the documentation does not contain them.

## Source code

| Path | Content |
| --- | --- |
| `crates/narabe_core` | The rules for the displays, without `unsafe` code and without calls to macOS |
| `crates/narabe_core/src/display.rs`, `sizes.rs` | A display with its modes, the recommended sizes, and the sizes with equal texts |
| `crates/narabe_core/src/diagonal.rs` | The size of a display that the user enters |
| `crates/narabe_core/src/layout.rs` | The arrangement. Each change keeps the rules of macOS for the positions. |
| `crates/narabe_core/src/desk.rs`, `names.rs` | The saved arrangements, and the names of the displays |
| `crates/narabe_core/src/trial.rs` | The steps from a new arrangement to the answer of the user, or back to the earlier arrangement |
| `crates/narabe_core/src/reconnection.rs` | Remembers the arrangements of disconnected displays, and limits the automatic arrangements |
| `crates/narabe_core/src/ddc.rs` | The messages of DDC/CI |
| `crates/narabe_core/src/request.rs` | Reads the addresses that start with `narabe://` |
| `crates/narabe_macos` | All calls to macOS. All `unsafe` code is in this crate. It does not depend on GPUI. |
| `crates/narabe_macos/src/displays.rs`, `arrangement.rs` | Reads the displays, reports their changes, each wake-up, and each new color profile, and applies an arrangement |
| `crates/narabe_macos/src/brightness.rs` | Selects one of the three methods for the brightness of a display, and scales the table of the color profile for the dimming by software |
| `crates/narabe_macos/src/av_service.rs`, `private.rs` | The connection to an external display, and the functions of macOS without a public interface |
| `crates/narabe_macos/src/hotkey.rs`, `key_monitor.rs`, `system_shortcuts.rs` | The shortcuts of the app, the keys during the recording of a shortcut, and the active shortcuts of macOS |
| `crates/narabe_macos/src/status_item.rs`, `login_item.rs` | The icon in the menu bar, and the login item |
| `crates/narabe` | The app |
| `crates/narabe/src/desktop.rs` | The state of the app. It changes the displays, and passes the time and the results of macOS to the trial. |
| `crates/narabe/src/brightness.rs` | The thread that talks to the displays about their brightness, and checks each change over the cable |
| `crates/narabe/src/system.rs` | The interface between the app and `narabe_macos`. The tests replace it. |
| `crates/narabe/src/settings.rs` | The settings and the desks in the user defaults, and the names for the shortcuts of macOS |
| `crates/narabe/src/ui/panel` | The panel below the icon in the menu bar |
| `crates/narabe/src/ui/preferences.rs` | The pages of the settings |
| `crates/narabe/src/ui/confirmation.rs`, `identify.rs`, `toast.rs` | The question after a change, the numbers on the displays, and the messages |
| `crates/narabe/src/fixtures.rs` | A fake Mac for the tests and the images of the documentation |
| `resources/Info.plist` | The properties of the app bundle |
| `script/bundle` | Creates and signs the app bundle |
| `script/third-party-licenses` | Prints the licenses of all dependencies |
| `.github/workflows/ci.yml` | Checks each pull request and each commit on `develop` |
| `.github/workflows/display-check.yml` | Changes the size of the display on a virtual machine, and checks that a trial ends with the app and that **Keep** is permanent |
| `.github/workflows/build.yml` | Tests a commit and builds the app bundle for the next two workflows |
| `.github/workflows/nightly.yml` | Replaces the nightly build |
| `.github/workflows/release.yml` | Publishes a release |

### Rules for a change

- **Rules in `narabe_core`:** This crate gets the displays as values and returns an arrangement. It never reads the state of the Mac, so a test can create every combination of displays.
- **A fake Mac in the tests of the app:** A test must not change the displays or the login items of the Mac. Use `FakeMac` and `FakeLoginItem`.
- **A way back:** Apply a new arrangement with `Desktop::change`, which asks the user. Only an arrangement that the user confirmed before needs no question.
- **No end without a result:** A trial ends only if the user keeps the arrangement or if no connected display shows an unconfirmed one. A failure of macOS must never end it.
- **Complete permanent arrangements:** Pass each value of each display to macOS, also if it does not change. A trial has already changed the current values.
- **No waiting in the user interface:** The answer of an external display can need several hundred milliseconds. Send each command for the brightness to the thread in `brightness.rs`.
- **Certain connections only:** A command must never reach another display. `AvService::of` therefore returns no connection if it cannot confirm the identity of the display.
- **Private functions with an alternative:** Load a function without a public interface with `private::function`. The app must also work if macOS does not contain it.
- **A reason for each `unsafe` block:** Describe in a `SAFETY` comment why the call is correct.

## Sign the app with your own certificate

By default, `script/bundle` creates an ad hoc signature.
macOS cannot recognize two builds with an ad hoc signature as the same app.
A certificate from your own keychain gives your builds the same identity on your own Mac:

1. Open **Keychain Access**, and select **Keychain Access** > **Certificate Assistant** > **Create a Certificate**.
2. Enter a name, such as `Narabe Development`.
3. Select the identity type **Self Signed Root**.
4. Select the certificate type **Code Signing**.
5. Run the script with the name of the certificate:

   ```sh
   CODESIGN_IDENTITY="Narabe Development" script/bundle
   ```

> [!CAUTION]
> Never add a certificate or its private key to the repository.

## Branches

| Branch | Content | Effect of each new commit |
| --- | --- | --- |
| `develop` | The latest state. `develop` is the default branch. | A workflow replaces the prerelease `nightly`. |
| `main` | The released state | A workflow publishes a release with a new tag. |

To submit a change:

1. Create a branch from `develop`.
2. Write the commit messages in the format of [Conventional Commits](https://www.conventionalcommits.org).
3. Open a pull request to `develop`.
4. After the check succeeds, merge the pull request with **Squash and merge** or **Rebase and merge**.

## Publish a release

1. Open a pull request from `develop` to `main`:

   ```sh
   gh pr create --base main --head develop --title "Release" --body ""
   ```

2. After the check succeeds, merge the pull request with **Create a merge commit**.

The release workflow then tests the commit, builds the app, and creates the tag and the release.

- **Format of the tag:** `vYYYY.MM.DD-N`, for example `v2026.12.28-1`
- **Date:** The date in Japan at the start of the workflow
- **Number:** `N` counts the releases of the date and starts at 1.

| Situation | Action |
| --- | --- |
| You want to build the same commit again. | Run `gh workflow run release.yml --ref main`. The release gets the next number. |
| You want to update the cask before the daily update of the [Homebrew tap](https://github.com/seijikohara/homebrew-tap). | Run `gh workflow run update.yml --repo seijikohara/homebrew-tap`. |
| The release workflow fails. | Correct the cause, and run the workflow again. A failed workflow publishes no release. |
| The nightly workflow fails. | Correct the cause, and run the workflow again. The previous nightly build stays available. |

## Protected branches and tags

[Rulesets](https://github.com/seijikohara/narabe/rules) protect the branches and the release tags.
The rules apply to everyone, including administrators.

| Ruleset | Target | Rules |
| --- | --- | --- |
| `develop` | `develop` | No deletion and no force push. A change needs a pull request, a successful check, and a linear history. |
| `main` | `main` | No deletion and no force push. A change needs a pull request, a successful check, and a merge commit. |
| `release tags` | `v*` | Nobody can move or delete a tag. |

The tag `nightly` has no protection, because each nightly build moves the tag.

## Write the documents

The [document standard](https://github.com/seijikohara/homebrew-tap/blob/main/docs/document-standard.md) applies to all apps of the Homebrew tap.
The most important rules:

- **Sentences:** Write one fact in each sentence, in the active voice, with at most 25 words.
- **Nouns:** Repeat the noun instead of a demonstrative such as `this` or `those`.
- **Facts:** State measured values and conditions. Do not state an opinion or a guess.
- **Form:** Prefer a list or a table to a long explanation.
- **README:** Describe what the app does for its user. Technical elements belong in `CONTRIBUTING.md`.
