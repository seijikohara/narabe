# Contribute to Narabe

The document is for Rust developers who want to change Narabe.

- **App:** Narabe is a native macOS app, written in Rust.
- **User interface:** [GPUI](https://gpui.rs) draws the windows on the GPU. The controls and the icons come from [GPUI Kit](https://github.com/longbridge/gpui-kit), which contains GPUI.
- **Calls to macOS:** Only the crate `narabe_macos` calls macOS directly and contains `unsafe` code.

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
| Change the size of the main display several times, and check how long macOS keeps the size | `cargo run --package narabe_macos --example check_arrangement -- --change-the-displays` |

- **Approval:** A build on your own Mac needs no approval, and the ad hoc signature is sufficient.
- **Missing tools:** If the build fails with `xcrun: error: invalid active developer path`, run `xcode-select --install`.
- **More images:** With `--all` after the directory, the example `screenshots` renders more states. Use another directory for the additional images, because the documentation does not contain them.

> [!WARNING]
> The example `check_arrangement` changes your display. Run the example on a virtual machine, or let the workflow `display-check.yml` run the example for your pull request.

### Run the app without a bundle

With `cargo run`, the app has no bundle. Some parts work only in `target/bundle/Narabe.app`:

- The setting **Start at login**
- The addresses that start with `narabe://`
- The check that only one instance runs. Without the check, you can run your build next to the installed app.

### Read the log

| Command | Content of the terminal |
| --- | --- |
| `cargo run --release` | Errors |
| `RUST_LOG=warn cargo run --release` | Errors and warnings |
| `RUST_LOG=info cargo run --release` | Errors, warnings, and the displays that do not answer over DDC/CI |

## Source code

### Rules for the displays

The crate `crates/narabe_core` contains the rules, without `unsafe` code and without calls to macOS.

| Path in `crates/narabe_core/src` | Content |
| --- | --- |
| `display.rs`, `sizes.rs` | A display with its modes, the recommended sizes, and the sizes with equal texts |
| `diagonal.rs` | The size of a display that the user enters |
| `layout.rs` | The arrangement. Each change keeps the rules of macOS for the positions. |
| `desk.rs`, `names.rs` | The saved arrangements, and the names of the displays |
| `trial.rs` | The steps from a new arrangement to the answer of the user, or back to the earlier arrangement |
| `reconnection.rs` | The arrangements of disconnected displays, and the limit for automatic arrangements |
| `ddc.rs` | The messages of DDC/CI |
| `request.rs` | The parser for the addresses that start with `narabe://` |

### Calls to macOS

The crate `crates/narabe_macos` contains all calls to macOS and all `unsafe` code. The crate does not depend on GPUI.

| Path in `crates/narabe_macos/src` | Content |
| --- | --- |
| `displays.rs` | Reads the displays, and reports their changes, each wake-up, and each new color profile |
| `arrangement.rs` | Applies an arrangement |
| `brightness.rs` | Selects one of the three methods for the brightness of a display, and scales the table of the color profile for the dimming by software |
| `av_service.rs`, `private.rs` | The connection to an external display, and the functions of macOS without a public interface |
| `hotkey.rs`, `key_monitor.rs`, `system_shortcuts.rs` | The shortcuts of the app, the keys during the recording of a shortcut, and the active shortcuts of macOS |
| `status_item.rs`, `login_item.rs` | The icon in the menu bar, and the login item |

### App

The crate `crates/narabe` contains the app.

| Path in `crates/narabe/src` | Content |
| --- | --- |
| `desktop.rs` | The state of the app. The state changes the displays, and passes the time and the results of macOS to the trial. |
| `brightness.rs` | The thread that talks to the displays about their brightness, and checks each change over the cable |
| `system.rs` | The interface between the app and `narabe_macos`. The tests replace the interface. |
| `settings.rs` | The settings and the desks in the user defaults, and the names for the shortcuts of macOS |
| `theme.rs`, `../assets/theme.json` | The text sizes, the change between the light and the dark colors, and the colors of the components |
| `assets.rs` | The list of the icons that the executable contains |
| `windows.rs`, `popover.rs` | The creation of the windows, and the window of the panel |
| `ui/components.rs` | The building blocks that several windows use |
| `ui/panel` | The panel below the icon in the menu bar |
| `ui/preferences.rs` | The pages of the settings |
| `ui/confirmation.rs`, `ui/identify.rs`, `ui/toast.rs` | The question after a change, the numbers on the displays, and the messages |
| `fixtures.rs` | A fake Mac for the tests and the images of the documentation |

### Bundle and workflows

| Path | Content |
| --- | --- |
| `resources/Info.plist` | The properties of the app bundle |
| `script/bundle` | Creates and signs the app bundle |
| `script/third-party-licenses` | Prints the licenses of all dependencies |
| `.github/workflows/ci.yml` | Checks each pull request and each commit on `develop` |
| `.github/workflows/display-check.yml` | Changes the size of the display on a virtual machine, and checks that a trial ends with the app and that **Keep** is permanent |
| `.github/workflows/build.yml` | Tests a commit, and builds the app bundle for the workflows `nightly.yml` and `release.yml` |
| `.github/workflows/nightly.yml` | Replaces the nightly build |
| `.github/workflows/release.yml` | Publishes a release |

### States of a trial

A trial starts when Narabe shows an arrangement without a confirmation. `trial.rs` contains the states:

```mermaid
stateDiagram-v2
    [*] --> Asking: Change of the arrangement
    Asking --> Asking: Another change
    Asking --> [*]: Keep
    Asking --> Restoring: Revert, 15 seconds, or other displays
    Restoring --> [*]: macOS accepts the earlier arrangement
    Restoring --> Restoring: Rejection, next attempt after 1 second
    Restoring --> Waiting: No display is connected
    Waiting --> Restoring: A display connects
    Restoring --> Failed: Fifth rejection
    Failed --> Restoring: Revert, or other displays
    Failed --> [*]: The earlier arrangement is back
```

- **Keep:** The question also accepts **Keep** in the states `Restoring` and `Failed`.
- **Fifth rejection:** Narabe asks macOS for the last permanent arrangement. If macOS restores the arrangement, the trial ends.

### Rules for a change

- **Rules in `narabe_core`:** The crate gets the displays as values and returns an arrangement. The crate never reads the state of the Mac, so a test can create every combination of displays.
- **Fake Mac in the tests of the app:** A test must not change the displays or the login items of the Mac. Use `FakeMac` and `FakeLoginItem`.
- **Way back:** Apply an unconfirmed arrangement with `Desktop::change`, which asks the user. Only an arrangement that the user confirmed before needs no question.
- **No end without a result:** A trial ends only if the user keeps the arrangement or if no connected display shows an unconfirmed arrangement. A failure of macOS must never end a trial.
- **Complete permanent arrangements:** Pass each value of each display to macOS, also if the value does not change. A trial has already changed the current values.
- **Components of GPUI Kit:** Use a component of the library if the library has one for the role. For a component of the app, describe the reason in a comment.
- **No waiting in the user interface:** The answer of an external display can need several hundred milliseconds. Send each command for the brightness to the thread in `brightness.rs`.
- **Certain connections only:** A command must never reach another display. `AvService::of` therefore returns no connection if the function cannot confirm the identity of the display.
- **Private functions with an alternative:** Load a function without a public interface with `private::function`. The app must also work if macOS does not contain the function.
- **Reason for each `unsafe` block:** Describe in a `SAFETY` comment why the call is correct.

## Components and dependencies

- **Components:** Build the window with the components of [GPUI Kit](https://gpui-kit.com). Create an own element only if GPUI Kit has no component with the function, and describe the reason in a comment.
- **Versions:** Keep each crate at its latest version. The command `cargo update --dry-run --verbose` lists the crates with a newer version.
- **Older versions:** If another crate needs an older version, write the reason above the entry in `Cargo.toml`.
- **Unused crates:** Remove each crate and each feature that the code does not use.

## Sign the app with your own certificate

By default, `script/bundle` creates an ad hoc signature, so macOS cannot recognize two builds as the same app.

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
