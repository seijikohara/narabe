# Use Narabe

The guide is for people who installed Narabe.
For the installation, read the [README](../README.md#install).

- [Open the panel](#open-the-panel)
- [Select a display](#select-a-display)
- [Change the text size](#change-the-text-size)
- [Arrange the displays](#arrange-the-displays)
- [Keep or revert a change](#keep-or-revert-a-change)
- [Change the brightness](#change-the-brightness)
- [Save an arrangement as a desk](#save-an-arrangement-as-a-desk)
- [Change the settings](#change-the-settings)
- [Control Narabe from a script](#control-narabe-from-a-script)
- [Solve a problem](#solve-a-problem)
- [Use the keyboard](#use-the-keyboard)

## Open the panel

The icon of Narabe in the menu bar shows two displays.

| Goal | Action |
| --- | --- |
| Open or close the panel | Click the icon. |
| Close the panel | Press <kbd>Esc</kbd>, or click outside the panel. |
| Open the menu | Click the icon with the right button, or hold <kbd>⌃</kbd> and click the icon. |

The menu contains the commands **Match Text Sizes**, **Settings…**, and **Quit Narabe**.
**Match Text Sizes** uses the main display as the [reference](#match-the-text-sizes).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/panel-dark.png">
  <img src="images/panel-light.png" alt="The panel with a drawing of three displays, the text sizes, a sample text, the brightness, three buttons, and two desks" width="340">
</picture>

The panel has four parts, from top to bottom:

| Part | Content |
| --- | --- |
| Drawing | The connected displays with their real proportions and positions |
| Settings of the selected display | The text size, the brightness, and the commands for several displays |
| **Desks** | The saved arrangements for the connected displays |
| Lower edge | **Identify**, the settings, and the button that quits Narabe |

## Select a display

To see the settings of a display, click the display in the drawing.
Without a click, the panel shows the settings of the main display.

| Mark in the drawing | Meaning |
| --- | --- |
| Number | The number of the display. The numbers increase from left to right. |
| Thick upper edge | The menu bar, which marks the main display |
| Thick lower edge | The display of a MacBook |
| **Aa** | A text of the display in the current real size |
| Length below the drawing | The width of the selected display in millimeters |
| Grid | The distance between two lines is 10 cm. |

- **Hidden name:** If a display is too small for the name in the drawing, point to the display to see the name.
- **Displays of the same model:** The name contains the position as an addition, such as **Aoba 27U (left)**.

### Find the number of a display

Click **Identify** in the panel. Each display then shows the number, the name, and the size for 3 seconds.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/identify-dark.png">
  <img src="images/identify-light.png" alt="The sign in the middle of a display with the number 1, the name Aoba 27U (left), and the size 1920 × 1080" width="340">
</picture>

A display that [shows the image of another display](#show-the-same-image-on-two-displays) has no number of its own on the screen.

## Change the text size

The size of the desktop decides how large texts are and how much space you have.
A smaller desktop has larger texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/preview-dark.png">
  <img src="images/preview-light.png" alt="The panel while the pointer is on the second letter. The sample shows a text with a height of 3.4 mm, and the note below the sample says 1600 × 900." width="340">
</picture>

1. Select the display.
2. Below **Text size**, point to a letter. The sample shows a text in the real size after the change.
3. Click the letter. Narabe changes the size and [asks whether you want to keep the change](#keep-or-revert-a-change).

- **Order:** The letters start with **Larger text** on the left side and end with **More space** on the right side.
- **Current size:** A point below a letter marks the current size.
- **Height:** The number next to the sample is the height of a capital letter in millimeters.
- **Content of the row:** The row contains the sizes that fill the display without distortion.

Two lists next to **Text size** contain the other values:

| Control | Content |
| --- | --- |
| Size, such as **1920 × 1080** | All sizes that macOS offers. **Low resolution** marks a size with less sharp texts. |
| Rate, such as **60 Hz** | The refresh rates for the current size. The control is visible only if the display has more than one rate. |

After a change of the size, Narabe keeps the refresh rate if the display offers the rate for the size. Otherwise, Narabe selects the highest rate.

### Match the text sizes

1. Select the display with the correct text size. The selected display is the reference and does not change.
2. Click **Match text sizes**. Narabe changes the sizes of the other displays in one step.
3. Click **Keep**.

Narabe selects the size at which the texts are closest to the texts on the reference, and prefers sizes with sharp texts.
A difference can remain, because macOS offers only some sizes for each display.

> [!NOTE]
> A display without a physical size keeps the current size. To include the display, [enter the size](#enter-the-size-of-a-display).

The button is not available in three cases. Point to the button to see the reason:

- The other displays already have the closest size.
- The selected display does not report a physical size.
- No other display reports a physical size.

### Enter the size of a display

Some televisions and projectors report no physical size or a wrong size.
Narabe calculates the samples, the drawing, and the matching texts with the size that you enter.

1. Select the display.
2. Click **Enter size…** next to the note about the missing size. If Narabe knows the size, click the button with the diagonal below the sample, such as **Diagonal 27.1 in**.
3. Enter the diagonal of the image.
4. Press <kbd>Return</kbd>, or click **Save**.

| Fact | Value |
| --- | --- |
| Unit | Centimeters in regions with the metric system, otherwise inches |
| Accepted values | 5 to 500 inches, or 13 to 1270 centimeters, with a point or a comma before the decimals |
| Validity | Narabe saves the value for the display, and prefers the value to the reported size. |

To use the reported size again, click the button with the diagonal, and click **Reset**.

## Arrange the displays

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/arrange-dark.png">
  <img src="images/arrange-light.png" alt="The panel while the pointer drags the MacBook below the left display. A dashed border shows the place after the drag." width="340">
</picture>

| Goal | Action |
| --- | --- |
| Move a display | Drag the display in the drawing. The dashed border shows the place after the drag. |
| Cancel a drag | Press <kbd>Esc</kbd> before you release the button. |
| Change the main display | Select the display and click **Make main**, or drag the menu bar in the drawing to the display. |
| Exchange two displays of the same model | Click **Swap**. |

- **No gaps:** Each display must touch another display, because macOS allows no gaps.
- **Alignment:** While you drag, a display aligns with the edges and the middle of the display that it touches. For another position, use the keyboard.
- **Use of Swap:** **Swap** helps if macOS confuses two equal displays, for example after a sleep. The button is visible only with exactly two displays of the same model.

### Move a display with the keyboard

1. Press <kbd>Tab</kbd> until a display in the drawing has the focus.
2. Press an arrow key to select another display.
3. Hold <kbd>⌥</kbd> and press an arrow key. The display moves by 20 points in the drawing. With <kbd>⌥⇧</kbd>, the display moves by 1 point.
4. Press <kbd>Return</kbd> to try the arrangement, or <kbd>Esc</kbd> to cancel the arrangement.

The real displays do not change before you press <kbd>Return</kbd>.
Narabe then [asks whether you want to keep the arrangement](#keep-or-revert-a-change).

### Show the same image on two displays

1. Select the display that must show another image.
2. Click **Mirror**.
3. Select a display below **Show the image of**.

The drawing then shows the selected display as a small number inside the other display.
A display that shows another image has no text size of its own in the panel.

To end the mirroring:

1. Click the small number.
2. Click **Stop mirroring**. The display then appears on the right side of the other displays.

## Keep or revert a change

After each change of the sizes, the refresh rates, or the arrangement, a question appears on every display.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/confirmation-dark.png">
  <img src="images/confirmation-light.png" alt="The question “Keep this arrangement?” with 11 remaining seconds and the buttons Revert and Keep" width="340">
</picture>

| Goal | Action |
| --- | --- |
| Keep the change | Click **Keep**, or press <kbd>Return</kbd>. |
| Restore the earlier arrangement | Click **Revert**, press <kbd>Esc</kbd>, or wait 15 seconds. |

> [!TIP]
> If a display shows no image after a change, wait. The earlier arrangement returns without an action.

Narabe does not ask in three cases:

- You apply a [desk](#save-an-arrangement-as-a-desk), or you connect the displays of a desk.
- You change the brightness.
- You turned off [**Ask before keeping a change**](#general).

### Events during the question

| Event | Effect |
| --- | --- |
| You make another change. | The 15 seconds start again. **Revert** then restores the arrangement before the first change. |
| You apply a desk. | Narabe first restores the earlier arrangement. |
| Another display connects or disconnects. | Narabe does not wait for an answer, and immediately restores the earlier arrangement of the connected displays. |
| No display is connected. | Narabe restores the arrangement when the first display appears. |
| Narabe quits. | macOS restores the last permanent arrangement. |

Three controls are not available during the question, because the effect of the controls is permanent:

- **Save as desk…** in the panel
- **Update** in the panel
- [**Ask before keeping a change**](#general) in the settings

### Rejection of the earlier arrangement

macOS can reject the earlier arrangement, for example while another app fills the screen. The question then stays:

1. Narabe tries again each second.
2. After five attempts, Narabe asks macOS for the last permanent arrangement, which your change did not replace.
3. If the earlier arrangement still does not return, click **Revert** to try again, or quit Narabe.

## Change the brightness

Select a display, and move the slider next to the sun.
At 0%, the image of a Mac or a dimmed display stays visible.

Narabe selects the first method that works for the display:

| Method | Displays | Note below the slider |
| --- | --- | --- |
| macOS controls the backlight. | The display of a Mac and displays of Apple | None |
| Narabe sends a command over the cable (DDC/CI). | External displays that answer the commands | None |
| Narabe darkens the image. | All other displays | **Dimmed by software** |

With the first two methods, Narabe sends nothing after a reconnection, because the display keeps the value.

### Displays with commands over the cable

- **Check of a change:** One second after you change the brightness, Narabe reads the value of the display once.
- **Ignored change:** If the display has another brightness, the slider returns to the value of the display, and [a note](#notes-in-the-panel) appears. A difference of up to 5.5 percentage points counts as rounding.
- **Search for the method:** For a display without an answer, Narabe needs about half a second to select the method. Until then, you see **Reading the brightness…**.
- **Further attempts:** Some displays answer only some seconds after a sleep. Narabe therefore tries the commands again after a sleep and when you open the panel, with at least 5 seconds between two attempts.
- **Late answer:** When the display answers, Narabe ends the dimming by software.

### Displays with dimming by software

- **Colors:** The dimming reduces all colors by the same factor. The correction of the colors by the color profile stays, also after you select another profile.
- **Unusable color table:** If macOS reports a dark or an invalid color table, Narabe dims the image without the correction. At 100%, macOS restores the correction.
- **Several dimmed displays:** All dimmed images become bright for a moment when you start to dim another display, or when you return a display to 100%. macOS can restore only the images of all displays together.

macOS removes the dimming in some situations. Narabe then applies the dimming again:

| Situation | Reaction of Narabe |
| --- | --- |
| The Mac wakes up, a display connects, or you select another color profile. | Narabe restores the image for a moment, reads the color profile, and applies the dimming again. |
| Narabe quits. | Narabe saves the dimming of each display, and applies the dimming again at the next start. |

macOS can also reject the dimming:

| Rejection | Effect | Next attempts |
| --- | --- | --- |
| After a change of the color profile | The image stays bright. | When you change the brightness, after a sleep, after a change of the displays, and after the next change of the profile |
| Of the saved dimming at the start | Narabe keeps the saved value. If you select another brightness, your value replaces the saved value. | After a sleep, after a change of the displays, and when you open the panel |

## Save an arrangement as a desk

A desk contains the sizes, the refresh rates, the positions, the mirroring, and the brightness of all connected displays.

1. Arrange your displays.
2. Click **Save as desk…** in the panel.
3. Enter a name, such as `Office`, and click **Save**.

Narabe applies the desk when you connect exactly the same displays again. The message **Applied the desk Office** appears.

| Goal | Action |
| --- | --- |
| Apply a desk | Click the name in the panel. Narabe does not ask whether you want to keep the arrangement. |
| Replace a desk with the current arrangement | Click **Update** next to the name. |
| Rename or delete a desk | Open the [settings](#desks). |

- **Check mark:** The mark shows the desk that matches the current state of the displays. **Update** is visible only for the other desks.
- **Brightness and check mark:** The check mark ignores a brightness that macOS controls, because macOS adapts the brightness to the light in the room.
- **Content of the list:** The panel lists only the desks for the connected displays.
- **Closed MacBook:** A MacBook with a closed lid is another combination, because macOS turns the display off. Save another desk for the combination.

### Select the desk for a connection

If several desks have the same displays, Narabe automatically applies the desk that you saved last.
To select another desk, turn off [**Apply when these displays are connected**](#desks) for the desks that you saved later.

Displays can disappear for a short time, for example during a sleep.
If the same displays return within 10 seconds, they keep the arrangement from before the gap, also if the arrangement differs from the desk.

### Apply the desk at the start of Narabe

To apply the desk also when Narabe starts, turn on [**Apply the desk when Narabe starts**](#general).

- **Question:** Narabe [asks whether you want to keep the arrangement](#keep-or-revert-a-change), and changes the brightness after you click **Keep**.
- **Your brightness:** If you change the brightness of a display during the question, the display keeps your value.
- **Same arrangement:** If the displays already have the arrangement of the desk, Narabe changes only the brightness and does not ask.

### Limits of a desk

- **Missing size:** If a display does not offer the saved size, for example with another cable, the display keeps the current size.
- **Rejection:** If macOS rejects the arrangement of a desk, a message shows the reason. The brightness then also stays the same.
- **Repeated disconnection:** A size or a refresh rate can disconnect a display, for example with an unsuitable cable. Narabe therefore arranges the same displays automatically at most three times in one minute.
- **End of the repetition:** After the third time, a message says that Narabe stopped. To apply the desk again, click the desk in the panel.

## Change the settings

To open the settings, click the button **Settings** at the lower edge of the panel, or press <kbd>⌘,</kbd> while the panel is open.

The list on the left side of the window contains the pages **General**, **Shortcuts**, and **Desks**.
Narabe saves each change immediately.

### General

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/settings-general-dark.png">
  <img src="images/settings-general-light.png" alt="The page General with the start at login, the question before keeping a change, and the desk at the start" width="560">
</picture>

Bold values are the defaults.

| Setting | Values | Effect |
| --- | --- | --- |
| **Start at login** | On, **Off** | macOS starts Narabe when you log in. |
| **Ask before keeping a change** | **On**, Off | Narabe [asks after a change](#keep-or-revert-a-change). Without an answer, the earlier arrangement returns after 15 seconds. |
| **Apply the desk when Narabe starts** | On, **Off** | At the start, Narabe applies the [desk](#save-an-arrangement-as-a-desk) of the connected displays. Narabe ignores a desk without **Apply when these displays are connected**. |

> [!WARNING]
> Without the question, Narabe keeps each change immediately.
> A display that shows no image stays dark until you change the size again.

- **Setting during a question:** While Narabe [asks about a change](#keep-or-revert-a-change), you cannot change **Ask before keeping a change**.
- **Login items:** While **Start at login** is on, the System Settings list Narabe in the login items. If you remove Narabe from the login items, the setting changes to **Off**.
- **Start after an update:** macOS asks for another [approval](../README.md#approve-the-app) after each update. Start the app once after an update and approve the app, so that Narabe can start at the next login.
- **Version:** The lower edge of the window shows the version of Narabe. **Narabe on GitHub** opens the website of the project.
- **Appearance:** Narabe follows the light or dark appearance of macOS.

### Shortcuts

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/settings-shortcuts-dark.png">
  <img src="images/settings-shortcuts-light.png" alt="The page Shortcuts with five commands and two desks. Three commands and one desk have a shortcut." width="560">
</picture>

The shortcuts work in every app. After the installation, no command has a shortcut.

| Command | Effect |
| --- | --- |
| **Match text sizes** | [Matches the texts](#match-the-text-sizes) of all displays with the main display |
| **Larger text**, **Smaller text** | Selects the next size on the display with the pointer |
| **Brighter**, **Darker** | Changes the brightness of the display with the pointer by one sixteenth |
| Name of a desk | Applies the desk |

If the last reading or change of the brightness is more than 2 seconds old, Narabe first reads the current brightness.
A display with dimming by software needs no reading.

To set a shortcut:

1. Click the button next to the command. The button shows **Press the keys**.
2. Press the keys of the shortcut. A shortcut needs <kbd>⌘</kbd>, <kbd>⌃</kbd>, or <kbd>⌥</kbd>. A function key works alone.

| Goal | Action |
| --- | --- |
| Remove the shortcut | Press <kbd>⌫</kbd> while the button shows **Press the keys**. |
| Cancel the change | Press <kbd>Esc</kbd>, or select another page, another app, or **Close** in the menu. |

- **Arrow keys:** The arrow keys cannot be a part of a shortcut.
- **Menus during the recording:** While the button shows **Press the keys**, the menus of Narabe do not react to the keyboard. For example, <kbd>⌘Q</kbd> becomes the shortcut, and Narabe does not quit.
- **Shortcuts of macOS:** Narabe reads the active shortcuts of macOS when you open the settings, and again when you return to the window.

> [!NOTE]
> macOS does not report the shortcuts of the Apple menu, so the page shows no note for the shortcuts of the menu. For example, <kbd>⌃⌘Q</kbd> locks the screen.

The page shows a note in four cases:

| Note | Cause and solution |
| --- | --- |
| **macOS uses ….** | The same shortcut is active in the System Settings. Set another shortcut, or change the shortcut of macOS in **System Settings** > **Keyboard** > **Keyboard Shortcuts**. |
| **… has no shortcut now, because it had ….** | Another command or desk had the shortcut, and lost the shortcut. |
| **macOS did not report its shortcuts (error …). Narabe cannot find shortcuts that macOS also uses.** | Narabe cannot compare the shortcuts. Compare your shortcut with the list in the System Settings. |
| **macOS did not report the pressed keys** | The recording did not start. Click the button again. |

### Desks

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/settings-desks-dark.png">
  <img src="images/settings-desks-light.png" alt="The page Desks with the desks Studio and Reading. Each desk has a field for the name, a list of the displays, a switch, and a trash can." width="560">
</picture>

The page lists all desks, also the desks of disconnected displays.

| Goal | Action |
| --- | --- |
| Rename a desk | Change the text in the field. Narabe saves the name while you type. |
| Apply the desk only when you ask for the desk | Turn off **Apply when these displays are connected**. |
| Delete a desk | Click the trash can, and click **Delete**. |

> [!CAUTION]
> You cannot restore a deleted desk.

## Control Narabe from a script

Scripts and other apps control Narabe with addresses. macOS starts Narabe if Narabe does not run.
The option `-g` of `open` keeps the current app in front:

```sh
open -g "narabe://desk?name=Office"
```

| Address | Effect |
| --- | --- |
| `narabe://desk?name=Office` | Applies the desk with the name |
| `narabe://match` | Matches the texts of all displays with the main display |
| `narabe://match?reference=builtin` | Matches the texts with another display |
| `narabe://size?display=main&width=1920` | Selects the size with the width |
| `narabe://size?display=main&text=larger` | Selects the next size with larger texts. Use `smaller` for smaller texts. |
| `narabe://brightness?level=40` | Changes the brightness of all displays, from 0 to 100 percent |
| `narabe://brightness?display=builtin&level=40` | Changes the brightness of one display |

The options `display` and `reference` accept three kinds of values:

| Value | Display |
| --- | --- |
| `main` | The main display |
| `builtin` | The display of the Mac |
| Another text | The display with the name in the panel, such as `Aoba%2027U%20(left)` |

- **Quotation marks:** Put the address in quotation marks, and separate the options with `&`.
- **Spaces:** Write `%20` for a space in a name.
- **Letters:** Capital and small letters from A to Z are equal in a name.
- **Width:** Use a width from the row of letters in the panel. To see the size, point to a letter. Narabe does not accept the other sizes.
- **Question:** After `match` and `size`, Narabe [asks whether you want to keep the change](#keep-or-revert-a-change). To change the displays without a question, use a desk.

## Solve a problem

| Problem | Cause and solution |
| --- | --- |
| A display shows no image after a change. | Wait 15 seconds, or press <kbd>Esc</kbd>. The earlier arrangement returns. If the arrangement does not return, [quit Narabe](#rejection-of-the-earlier-arrangement). |
| **Dimmed by software** appears for an external display. | The display does not answer commands. If the menu of the display has a setting for DDC/CI, turn on the setting, wait 5 seconds, and open the panel again. |
| The slider returns to the earlier position, or the brightness stays the same. | The display ignores the command. Use the buttons on the display. |
| **Match text sizes** is not available. | Point to the button to see [the reason](#match-the-text-sizes). |
| The texts still have a small difference. | macOS offers no closer size for the display. |
| Two equal displays have the wrong sides. | Click **Swap**. |
| A desk is not in the panel. | The connected displays are not the displays of the desk. The [settings](#desks) list the displays of each desk. |
| Narabe applies the wrong desk. | Turn off [**Apply when these displays are connected**](#desks) for the other desks. |
| The icon is not in the menu bar. | The menu bar has too little space. Close another app, or open Narabe again to see the panel or the settings. |

If the solution does not help, [open an issue](https://github.com/seijikohara/narabe/issues).

### Notes in the panel

| Text | Cause and solution |
| --- | --- |
| **No display is connected. Connect one to arrange it.** | macOS reports no display. Connect a display. |
| **This display does not report its physical size, so Narabe cannot show a text in its real size.** | A projector or a television is a possible cause. Click **Enter size…**, and [enter the size](#enter-the-size-of-a-display). |
| **The display with the panel does not report its physical size. Select it, and enter its size.** | Narabe needs the size of both displays for a sample. [Enter the size](#enter-the-size-of-a-display) of the display with the panel. |
| **Enter a number from … to ….** | The text is not a number, or no display has the size. Correct the number. |
| **Reading the brightness…** | Wait until the display answers. |
| **The display does not report its brightness. Use the buttons on it.** | The display stopped answering. Open the panel again, or use the buttons on the display. |
| **The display rejected the change. Use the buttons on it.** | The display did not accept the brightness. Try again, or use the buttons on the display. |
| **The display ignored the change. Use the buttons on it.** | One second after the change, the brightness of the display differs from the slider. Use the buttons on the display. |
| **Another desk has this name. Enter another one.** | Each desk needs a different name. Enter another name. |
| **First, keep or revert the new arrangement** | Narabe [asks about a change](#keep-or-revert-a-change). Click **Keep** or **Revert** in the question. The settings show the same note. |

### Notes in the question

| Text | Cause and solution |
| --- | --- |
| **Otherwise, the earlier arrangement returns.** | No action is necessary to restore the earlier arrangement. |
| **macOS rejected the earlier arrangement. Narabe tries again each second.** | Wait some seconds. If another app fills the screen, leave the full screen of the app. |
| **The earlier arrangement did not return. Click Revert to try again.** | macOS rejected all attempts. Click **Revert**, or quit Narabe. macOS then restores the last permanent arrangement. |

### Notes in the settings

The page **General** shows two notes below **Start at login**:

| Text | Cause and solution |
| --- | --- |
| **macOS blocks the start. Turn the switch on, and allow Narabe in the System Settings.** | You turned off the login item in the System Settings. Turn on the switch. The System Settings open, and you can allow Narabe. |
| **The login item did not change: …** | macOS rejected the change. The end of the text contains the reason of macOS. The login items are in **System Settings** > **General** > **Login Items & Extensions**. |

The page **Desks** shows **Enter a name that no other desk has.** if the name is empty or belongs to another desk. The desk then keeps the last correct name.

The section [Shortcuts](#shortcuts) explains the notes on the page **Shortcuts**.

### Messages

A message appears at the lower edge of the display for 4 seconds, or for 8 seconds if the message reports a problem.
To close a message earlier, click the message.

| Message | Cause and solution |
| --- | --- |
| **Narabe is ready. Click the displays in the menu bar** | The message appears only after the first start. |
| **Some saved settings were not readable. Check your desks and shortcuts** | Narabe removed only the unreadable parts, and [kept a copy](#restore-unreadable-settings) of the earlier settings. |
| **Applied the desk …** | You connected the displays of the desk, or [Narabe started](#general) while the displays were connected. |
| **Narabe no longer arranges these displays, because they disconnected several times** | The displays possibly reject a size or a refresh rate of the [desk](#save-an-arrangement-as-a-desk). Check the cable, select other values, and click **Update**. |
| **macOS restored the earlier arrangement** | macOS rejected the attempts of Narabe, but the permanent arrangement of macOS returned. No action is necessary. |
| **macOS did not restore the earlier arrangement. Click Revert to try again, or quit Narabe** | [The question](#keep-or-revert-a-change) is still open. If you quit Narabe, macOS restores the last permanent arrangement. |
| **The displays of the desk … are not connected** | Connect all displays of the desk, and disconnect the others. |
| **… is not available, because another app uses it** | Narabe cannot use the shortcut. [Set another shortcut](#shortcuts), or remove the shortcut in the other app and start Narabe again. |
| **macOS did not accept the arrangement (error …)** | macOS rejected the change. Try another size or position. |
| **The display does not offer the size …** | The sizes of the display changed. Open the panel again, and select another size. |
| **The display is not connected** | The display disconnected during the change. Connect the display again. |

### Messages about an address

A wrong [address](#control-narabe-from-a-script) shows a message, and Narabe changes nothing.

| Message | Solution |
| --- | --- |
| **… is not a command of Narabe** | Use only the addresses in the table. |
| **The option … is unknown** | Use only the options of the address. |
| **The option … conflicts with another option** | Use each option once. Use either `width` or `text`. |
| **The option … is missing** | Add the option. |
| **The value … of the option … is not valid** | Correct the value. The brightness is a whole number from 0 to 100, and the width is a whole number from 1. |
| **You have no desk with the name …** | Compare the name with the names in the settings. |
| **The display is not connected** | Compare the name with the name in the panel. The addition, such as **(left)**, changes with the position. |
| **The display has no size with the width …** | Use a width from the row of letters in the panel. |

### Restore unreadable settings

If a part of the saved settings is not readable, Narabe uses the default for the part.

- **Desks:** A desk without a readable name or arrangement disappears from the list.
- **Copy:** Before the change, Narabe saves a copy of all earlier settings. The next copy replaces the earlier copy.

To see the copy, run the command:

```sh
defaults read io.github.seijikohara.narabe UnreadableSettings
```

## Use the keyboard

The shortcuts for the commands and the desks work in every app. You [set the shortcuts](#shortcuts) in the settings.

The keys in the table work in the panel and in the settings:

| Keys | Action |
| --- | --- |
| <kbd>Tab</kbd> <kbd>⇧Tab</kbd> | Select the next or the previous control |
| <kbd>Return</kbd> <kbd>Space</kbd> | Click the selected control |
| <kbd>⌘,</kbd> | Show the settings |
| <kbd>⌘W</kbd> <kbd>Esc</kbd> | Close an open list, or cancel the current action, such as a drag. Without a current action, close the panel or the window. |
| <kbd>⌘H</kbd> <kbd>⌥⌘H</kbd> | Hide Narabe, or hide all other apps |
| <kbd>⌘Q</kbd> | Quit Narabe |

The settings have additional keys:

| Part | Keys | Action |
| --- | --- | --- |
| Window | <kbd>⌘M</kbd> | Move the window to the Dock |
| List of the pages | <kbd>↑</kbd> <kbd>↓</kbd> | Select the next or the previous page in the list |
| List of the pages | <kbd>Return</kbd> | Show the selected page |

Some keys work only while a part of the panel has the focus:

| Part | Keys | Action |
| --- | --- | --- |
| Display in the drawing | <kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | Select the next display on the side of the arrow |
| Display in the drawing | <kbd>⌥</kbd> and an arrow key | Move the display by 20 points |
| Display in the drawing | <kbd>⌥⇧</kbd> and an arrow key | Move the display by 1 point |
| Display in the drawing | <kbd>Return</kbd> | Try the arrangement |
| Display in the drawing | <kbd>Esc</kbd> | Cancel the arrangement |
| Row of letters | <kbd>←</kbd> <kbd>→</kbd> | Show a larger or a smaller text in the sample |
| Row of letters | <kbd>Return</kbd> <kbd>Space</kbd> | Apply the size in the sample |
| Brightness | <kbd>←</kbd> <kbd>→</kbd> | Change the brightness by one sixteenth |
| Brightness | <kbd>Page Up</kbd> <kbd>Page Down</kbd> | Change the brightness by 10 percentage points |
| Brightness | <kbd>Home</kbd> <kbd>End</kbd> | Select 0% or 100% |
| Open list | <kbd>↑</kbd> <kbd>↓</kbd> <kbd>Tab</kbd> <kbd>⇧Tab</kbd> | Select the next or the previous entry |
| Open list | <kbd>Home</kbd> <kbd>End</kbd> | Select the first or the last entry |
| Open list | The first characters of an entry | Select the entry |
| Open list | <kbd>Return</kbd> <kbd>Space</kbd> | Apply the selected entry |
| Name of a new desk | <kbd>Return</kbd> | Save the desk |
| Diagonal of a display | <kbd>Return</kbd> | Save the size |
