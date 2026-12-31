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
  <img src="docs/images/panel-light.png" alt="The panel with a drawing of two external displays and a MacBook. Below it are seven text sizes for the left display, a sample text with a height of 2.9 mm, the brightness, three buttons, and the desks Studio and Reading." width="340">
</picture>

</div>

Narabe is a menu bar app that arranges the displays of Macs with Apple silicon.
It is a native app, written in Rust. [GPUI](https://gpui.rs) draws the windows on the GPU.

- **Equal text sizes:** Select the display with the correct text size. One click then changes the other displays to the closest size.
- **Samples in real size:** Before a change, the panel shows a text in its new size. It also shows the height of the letters in millimeters.
- **A drawing in real proportions:** Drag a display to move it, or use the keyboard for steps of one point.
- **Desks:** Narabe saves the arrangement, the sizes, and the brightness under a name. It restores them when you connect the same displays again.
- **A way back:** After a change, Narabe asks whether you want to keep it. Without an answer, the earlier arrangement returns after 15 seconds.
- **Brightness:** One slider for each display controls the backlight of a Mac or an external display. If a display does not support this, Narabe darkens the image.
- **Commands for scripts:** A script changes the displays with an address such as `narabe://desk?name=Office`.
- **No network access:** Narabe contains no cloud service, no account, and no telemetry.

The name means "arrange side by side" in Japanese.

## Install

You need a Mac with Apple silicon and macOS 14 or later.
Narabe does not support Macs with an Intel processor.
Development and tests use macOS 26. Earlier versions are untested.

Narabe needs no permission in the System Settings and no administrator rights.

### Install with Homebrew

1. Run this command:

   ```sh
   brew install --cask seijikohara/tap/narabe
   ```

2. [Approve the app](#approve-the-app).

To update the app, run `brew upgrade --cask narabe`.
The cask contains a new release within one day.

To remove the app, run `brew uninstall --cask narabe`.
With the option `--zap`, Homebrew also removes your settings.

For the nightly build, use the cask `seijikohara/tap/narabe@nightly` instead.
It contains the latest commit of the `develop` branch.
A nightly build has no version for Homebrew, so `brew upgrade` skips it unless you name the cask.
You can install only one of the two casks.

### Install without Homebrew

1. Download one of these builds:

   | Build | Content | Download |
   | --- | --- | --- |
   | Release | The latest release, from the `main` branch | [`Narabe-arm64.zip`](https://github.com/seijikohara/narabe/releases/latest/download/Narabe-arm64.zip) |
   | Nightly | The latest commit of the `develop` branch | [`Narabe-nightly-arm64.zip`](https://github.com/seijikohara/narabe/releases/download/nightly/Narabe-nightly-arm64.zip) |

2. Open the archive, and move **Narabe** to the **Applications** folder.
3. [Approve the app](#approve-the-app).

To update the app, repeat these steps. Narabe does not update itself.

### Approve the app

Apple has not notarized Narabe, so macOS blocks the first start.
Notarization needs a paid Apple Developer account, which this project does not have.
Approve the app only if you trust this repository:

1. Open **Narabe**. In the warning, select **Done**, not **Move to Trash**.
2. Open **System Settings**, and select **Privacy & Security**.
3. Scroll down to **Security**, and select **Open Anyway** next to the message about Narabe. The button disappears about one hour after step 1.
4. Enter your login password.

macOS asks again after each update, because it cannot recognize two builds as the same app.
[Apple describes these steps](https://support.apple.com/en-us/102445) in more detail.

### Verify the download

GitHub signs a record of the origin of each build.
To make sure that this repository produced your download, run this command before you open the archive:

```sh
gh attestation verify Narabe-arm64.zip --repo seijikohara/narabe
```

For the nightly build, use the name of its archive.
If the command reports an error, delete the archive and download it again.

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
- **Private functions:** The brightness needs functions of macOS without a public interface. If a later version of macOS does not contain them, Narabe dims by software.
- **Keys for the brightness:** Narabe does not react to the brightness keys of the keyboard. You can set your own shortcuts.
- **Old values:** The shortcuts **Brighter** and **Darker** continue from the last brightness that Narabe read or set. Open the panel to read the current value.

### Desks and shortcuts

- **Same displays:** You can apply a desk only while exactly its displays are connected. A MacBook with a closed lid is another combination.
- **Short gaps:** If the same displays return within 10 seconds, they keep the arrangement that they had. Narabe does not apply their desk.
- **Start of the app:** Narabe applies a desk automatically only when the connected displays change while it runs. It applies no desk at its own start.
- **Shortcuts of macOS:** Narabe compares a new shortcut with a fixed list of the usual shortcuts of macOS. It does not know the shortcuts that you changed in the System Settings.
- **Shortcuts of Narabe:** Shortcuts in its own menus work first, also while you record a new one. For example, <kbd>⌘Q</kbd> then quits Narabe.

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

Narabe uses the [MIT license](LICENSE).
The app bundle contains the licenses of all dependencies in `Contents/Resources/ThirdPartyLicenses.txt`.
