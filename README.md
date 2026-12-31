<div align="center">

<img src="docs/images/icon.png" alt="" width="112">

# Narabe

**The same text size on every display of your Mac**

[![CI](https://github.com/seijikohara/narabe/actions/workflows/ci.yml/badge.svg?branch=develop)](https://github.com/seijikohara/narabe/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/seijikohara/narabe?label=release)](https://github.com/seijikohara/narabe/releases/latest)
[![License](https://img.shields.io/github/license/seijikohara/narabe)](LICENSE)

[Install](#install) | [User guide](docs/guide.md) | [Contribute](CONTRIBUTING.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/panel-dark.png">
  <img src="docs/images/panel-light.png" alt="The panel with a drawing of two external displays and a MacBook. Below it are seven text sizes for the left display, a sample text with a height of 2.9 mm, the diagonal of 27.1 inches, the brightness, three buttons, and the desks Studio and Reading." width="340">
</picture>

</div>

Narabe is a menu bar app that arranges the displays of Macs with Apple silicon.
It is a native app, written in Rust. [GPUI](https://gpui.rs) draws the windows on the GPU.

- **Equal text sizes:** Select the display with the correct text size. One click then changes the other displays to the closest size.
- **Samples in real size:** Before a change, the panel shows a text in its new size. It also shows the height of the letters in millimeters.
- **A drawing in real proportions:** Drag a display to move it, or use the keyboard for steps of one point.
- **Desks:** Narabe saves the arrangement, the sizes, and the brightness under a name. It restores them when you connect the same displays again, and also at its start if you turn on the setting.
- **A way back:** After a change, Narabe asks whether you want to keep it. Without an answer, the earlier arrangement returns after 15 seconds.
- **Brightness:** One slider for each display controls the backlight of a Mac or an external display. If a display does not support this, Narabe darkens the image.
- **Commands for scripts:** A script changes the displays with an address such as `narabe://desk?name=Office`.
- **No network access:** Narabe contains no cloud service, no account, and no telemetry.

The name means "arrange side by side" in Japanese.

## Install

| Requirement | Value |
| --- | --- |
| Mac | Apple silicon. Narabe does not support an Intel processor. |
| macOS | 14 or later. Development and tests use macOS 26, and earlier versions are untested. |
| Permissions | None. Narabe also needs no administrator rights. |

### Install with Homebrew

1. Run the command:

   ```sh
   brew install --cask seijikohara/tap/narabe
   ```

2. [Approve the app](#approve-the-app).

| Task | Command |
| --- | --- |
| Update the app | `brew upgrade --cask narabe` |
| Remove the app | `brew uninstall --cask narabe` |
| Remove the app and your settings | `brew uninstall --zap --cask narabe` |
| Install the nightly build | `brew install --cask seijikohara/tap/narabe@nightly` |
| Update the nightly build | `brew upgrade --cask narabe@nightly` |

- **Release:** The cask contains a new release within one day.
- **Nightly build:** The build contains the latest commit of the `develop` branch. `brew upgrade` skips the build unless you name the cask, because the build has no version.
- **One cask:** You can install only one of the two casks at the same time.

### Install without Homebrew

1. Download a build:

   | Build | Content | Download |
   | --- | --- | --- |
   | Release | The latest release, from the `main` branch | [`Narabe-arm64.zip`](https://github.com/seijikohara/narabe/releases/latest/download/Narabe-arm64.zip) |
   | Nightly | The latest commit of the `develop` branch | [`Narabe-nightly-arm64.zip`](https://github.com/seijikohara/narabe/releases/download/nightly/Narabe-nightly-arm64.zip) |

2. Open the archive.
3. Move **Narabe** to the **Applications** folder.
4. [Approve the app](#approve-the-app).

> [!NOTE]
> Narabe does not update itself. To update the app, repeat the steps.

### Approve the app

macOS blocks the first start of Narabe, because Apple has not notarized the app.

- **Reason:** The notarization needs a paid Apple Developer account, which the project does not have.
- **Repetition:** macOS asks again after each update, because macOS cannot recognize two builds as the same app.

> [!IMPORTANT]
> Approve the app only if you trust the repository.

1. Open **Narabe**. macOS shows a warning.
2. In the warning, select **Done**, not **Move to Trash**.
3. Open **System Settings** > **Privacy & Security**.
4. Under **Security**, select **Open Anyway** next to the message about Narabe. The button disappears about one hour after step 1.
5. Enter your login password.

Apple describes the steps in [Safely open apps on your Mac](https://support.apple.com/en-us/102445).

### Verify the download

GitHub signs a record of the origin of each build.
Before you open the archive, run the command to make sure that the repository produced your download:

```sh
gh attestation verify Narabe-arm64.zip --repo seijikohara/narabe
```

- **Nightly build:** Use the name of the nightly archive, `Narabe-nightly-arm64.zip`.
- **Error:** If the command reports an error, delete the archive, and download the archive again.

## First steps

Narabe runs in the menu bar. Click the two displays in the menu bar to open the panel:

| Goal | Action |
| --- | --- |
| Select a display | Click it in the drawing |
| Move a display | Drag it in the drawing |
| Change the text size | Point to a letter to see the sample, and click the letter |
| Make the texts on all displays equally large | Select the display with the correct size, and click **Match text sizes** |
| Change the main display | Select the display, and click **Make main** |
| Keep a change | Click **Keep**, or press <kbd>Return</kbd> |
| Save the arrangement | Click **Save as desk…**, and enter a name |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/arrange-dark.png">
  <img src="docs/images/arrange-light.png" alt="The panel while the pointer drags the MacBook below the left display. A dashed border shows its new place." width="340">
</picture>

The [user guide](docs/guide.md) explains the panel, the desks, the settings, and the commands for scripts.

## Performance

| State | Measurement | Value |
| --- | --- | --- |
| In the menu bar | Memory | 22 MB |
| In the menu bar | CPU time in 10 min | 0.01 s |
| On the disk | Size of the app | 12 MB |

The values come from a release build on December 31, 2026. These conditions apply:

- **Mac:** Apple M2 Pro with 32 GB of memory and macOS 26.7.5.
- **Displays:** The built-in display and two external displays, which slept during the measurement.
- **Memory:** The physical footprint that the command `footprint` reports.
- **In the menu bar:** The panel and the settings are closed.

A closed panel needs no timer. Narabe then waits until macOS reports a change of the displays.

## Limits

### Text sizes and arrangement

- **Closest size:** Narabe selects only sizes that macOS offers. The texts on two displays can therefore still differ a little.
- **Physical size:** Some televisions and projectors do not report their size, or report a wrong one. Narabe shows a sample and matches the texts after you [enter the size](docs/guide.md#enter-the-size-of-a-display).
- **Touching displays:** Each display must touch another one, because macOS allows no gaps.
- **Not included:** Narabe does not rotate or disconnect displays, switch HDR, or create virtual displays.

### Brightness

- **Dimming by software:** If an external display does not answer the commands over its cable (DDC/CI), Narabe darkens the image instead.
- **No confirmation:** A display does not confirm a command over DDC/CI. Narabe reads the brightness one second after a change, and shows a note if the display ignored the change. If the display does not answer, Narabe shows no note.
- **Reading time:** Narabe needs about half a second to recognize that a display does not answer. It tries again after a sleep and when you open the panel, but at most every 5 seconds.
- **After a reconnection:** Narabe applies only the dimming by software again. With the other methods, the display itself keeps its value. A desk also sets the brightness.
- **After the end of Narabe:** macOS ends the dimming by software when Narabe quits. Narabe saves the dimming of each display, and applies it again at the next start.
- **Several dimmed displays:** When you start or end the dimming of one display, the other dimmed images become bright for a moment. macOS can restore only the images of all displays together.
- **Private functions:** The brightness needs functions of macOS without a public interface. If a later version of macOS does not contain them, Narabe dims by software.
- **Keys for the brightness:** Narabe does not react to the brightness keys of the keyboard. You can set your own shortcuts.

### Desks and shortcuts

- **Same displays:** You can apply a desk only while exactly its displays are connected. A MacBook with a closed lid is another combination.
- **Short gaps:** If the same displays return within 10 seconds, they keep the arrangement that they had. Narabe does not apply their desk.
- **Shortcuts of macOS:** Narabe compares a shortcut with the active shortcuts in the System Settings. macOS does not report the shortcuts of the Apple menu, for example <kbd>⌃⌘Q</kbd> for the lock screen.

## Prior art

| Project | Idea |
| --- | --- |
| [BetterDisplay](https://github.com/waydabber/BetterDisplay) | A menu bar app with the sizes and the brightness of all displays |
| [Display Menu](https://apps.apple.com/app/display-menu/id549083868) | The sizes, the refresh rates, and the mirroring in the menu bar |
| [EasyRes](http://blog.chrismiles.info/2013/09/easyres.html) | A preview of a size before the change |
| [m1ddc](https://github.com/waydabber/m1ddc) | Commands to external displays on Macs with Apple silicon |
| [MonitorControl](https://github.com/MonitorControl/MonitorControl) | Brightness of external displays over DDC/CI, and the waiting times for their answers |

Narabe is an independent project. It contains no code from these products.

## License

- **Narabe:** [MIT license](LICENSE)
- **Dependencies:** The app contains the licenses in `Contents/Resources/ThirdPartyLicenses.txt`.
