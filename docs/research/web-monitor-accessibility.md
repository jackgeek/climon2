# What a browser terminal can offer assistive technology

Research for [Establish what a browser terminal can offer assistive technology](https://github.com/jackgeek/climon2/issues/1140), part of [Chart the web monitor specification](https://github.com/jackgeek/climon2/issues/229). It builds on [xterm.js attack surface and mobile input limits](https://github.com/jackgeek/climon2/blob/research/web-monitor-xterm/docs/research/web-monitor-xterm.md) and does not repeat it. It feeds [Define what the web view promises about accessibility](https://github.com/jackgeek/climon2/issues/1141), which makes the decisions; this note only gathers facts.

Read on 2026-12-14. Source links are pinned:

- **xterm.js 6.0.0**, tag commit `f447274`.
- **VS Code** `main` at `58f8560`.
- **ttyd** `main` at `2922cb8`; **JupyterLab** `main` at `990c2ad`.
- **WCAG 2.2**, W3C Recommendation of 12 December 2024; **WAI-ARIA 1.2**, W3C Recommendation of 6 June 2023.
- **NVDA 2026.3.2** user guide; Apple's iPhone User Guide; Google's Android Accessibility Help; a JAWS quick start guide from 2018.

**Nothing here was measured.** No browser, phone or screen reader was run. Every finding carries one of these marks:

- **read (source)**: read in source code at the pinned revision.
- **read (docs)**: read in a specification or a vendor's document.
- **reported**: someone else's observation in an issue or pull request, not checked here.
- **inferred**: reasoning from what was read, not checked anywhere.

Open items are collected under [Unverified](#unverified).

## Summary

1. **Without `screenReaderMode`, a screen reader gets nothing from the session.** xterm.js hides its rendered rows from assistive technology and exposes only a text field labelled "Terminal input". The option is off by default. (read, source)
2. **With `screenReaderMode`, xterm.js adds two things:** a copy of the visible rows as a list, one item per row, and a hidden assertive live region that receives every printed character. It was built for NVDA on Windows and its documentation names only NVDA and macOS VoiceOver. Its source and typings name no phone screen reader, and a search of its issue tracker for TalkBack and for VoiceOver on iOS finds nothing. (read, source and docs)
3. **The live region is unsuited to full-screen applications and to the web view's design.** It stops after about 20 line feeds and is cleared only by a key press that xterm.js itself handles, or by its own text field losing focus. The web view owns its text field, so neither happens: after the first 20 lines of a session the region would say nothing more. Output that moves the cursor instead of feeding lines is appended without limit; an open pull request reports that this freezes the page with a full-screen application. (read, source; inferred; reported)
4. **The mode costs work per printed character and per row:** an event for every code point, a DOM rewrite of the changed rows at most once a second, and a forced layout per row on every resize and refresh. (read, source; reported)
5. **VS Code does not rely on either part.** It turns the option on only in its screen-reader mode, and gives the user an "accessible view": the whole buffer as plain text in a read-only editor. ttyd and JupyterLab only pass the option through; JupyterLab defaults it to off. (read, source and docs)
6. **The web view's planned "select and copy" box is the same shape as VS Code's accessible view:** scrollback as plain text in a read-only text box. A native text box is the one thing every screen reader on every platform can review by character, word and line. (read, docs; inferred)
7. **For the HTML parts, WCAG 2.2 level AA gives concrete numbers and rules:** 24 by 24 CSS pixel targets, 4.5:1 text and 3:1 component contrast, zoom to 200% not blocked, no loss at 320 CSS pixels wide, focus moved into a modal and returned on close, a close control inside every modal, toasts exposed as status messages, and no focused control wholly hidden behind sticky parts. Reduced motion is a media query; WCAG only asks for it at level AAA. (read, docs)
8. **The phone prototype meets few of these yet.** It has no ARIA roles or states at all, disables zoom in its viewport tag, places its text field off-screen with no label, and shows an armed modifier by colour alone. Its keys are 42 by 40 CSS pixels, above the AA minimum. (read, source of the prototype)
9. **Sticky modifiers match the operating systems' own Sticky Keys** (once latches, twice locks, third releases), but three states do not fit `aria-pressed`, which has two. The state needs to be in the button's name or description, and a modifier released by the next key needs announcing. (read, docs; inferred)
10. **A screen reader with a hardware keyboard takes keys before the page sees them:** VoiceOver's Quick Nav takes the bare arrow keys, VoiceOver and TalkBack use Control, Option or Alt as their own modifier, and NVDA and JAWS pass typing to the page only in focus or forms mode. Which of Esc, Tab and the arrows reach a web page in each case was not established. (read, docs)

## xterm.js 6.0.0 screen reader mode

### What exists without it

- The DOM renderer marks its row container and selection container `aria-hidden="true"` ([`DomRenderer.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/renderer/dom/DomRenderer.ts#L70-L74)). The WebGL addon draws to a canvas. Either way the session's text is absent from the accessibility tree. (read, source)
- A maintainer explains the attribute: the rows are a virtualised list and "simply not accessible without enabling `screenReaderMode`"; the project chose speed as the default ([pull request 5885](https://github.com/xtermjs/xterm.js/pull/5885), closed unmerged). (read, docs)
- What remains is the helper `<textarea>`: label "Terminal input", `aria-multiline="false"`, `tabindex="0"`, and `readOnly` when `disableStdin` is set ([`CoreBrowserTerminal.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/CoreBrowserTerminal.ts#L440-L453)). It is positioned at `left: -9999em` with zero width and height and `opacity: 0` ([`xterm.css`](https://github.com/xtermjs/xterm.js/blob/6.0.0/css/xterm.css#L61-L77)). The label is one of two localisable strings ([`LocalizableStrings.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/LocalizableStrings.ts)). (read, source)
- `screenReaderMode` defaults to `false` ([`OptionsService.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/common/services/OptionsService.ts#L38)). Its documentation is one sentence: it "will expose supporting elements in the DOM to support NVDA on Windows and VoiceOver on macOS" ([typings](https://github.com/xtermjs/xterm.js/blob/6.0.0/typings/xterm.d.ts#L239-L244)). It can be switched at run time; switching it off removes the elements ([`CoreBrowserTerminal.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/CoreBrowserTerminal.ts#L256-L264)). (read, source)

### What the mode adds

All of it is in one file, [`AccessibilityManager.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts). It works with any renderer, because it is separate from the renderers. (read, source)

**The row list.**

- A `div` with `role="list"` holds one `div` with `role="listitem"` and `tabindex="-1"` per visible row ([L62-L72](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L62-L72), [L387-L393](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L387-L393)). Each item's text is the row's text with trailing blanks trimmed, set with `textContent`; an empty row holds a no-break space. `aria-posinset` and `aria-setsize` give the row's place in the whole buffer ([L177-L200](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L177-L200)).
- The list lies over the terminal, transparent, with `pointer-events: none` and `user-select: text` ([`xterm.css`](https://github.com/xtermjs/xterm.js/blob/6.0.0/css/xterm.css#L139-L164)). Each row is stretched sideways so that a screen reader's highlight lines up with the drawn cells ([L425-L434](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L425-L434)).
- Only the visible rows exist. Scrollback is reached by scrolling: when focus moves onto the first or last item from its neighbour, the terminal scrolls one line and the items are rotated ([L210-L268](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L210-L268)). This depends on DOM `focus` events arriving on the items.
- Text carries no colour, bold, cursor position or link information. A selection made in the list is copied to the terminal's own selection ([L270-L365](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L270-L365)).
- The list is refreshed at most once a second ([`TimeBasedDebouncer.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/TimeBasedDebouncer.ts#L6)), a limit added after frequent updates crashed pages ([issue 3374](https://github.com/xtermjs/xterm.js/issues/3374)).

**The live region.**

- A `div` with `aria-live="assertive"`, no role and no `aria-atomic`, moved off-screen ([L81-L84](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L81-L84), [`xterm.css`](https://github.com/xtermjs/xterm.js/blob/6.0.0/css/xterm.css#L166-L172)).
- The parser fires an event for every printed code point, in the order printed, plus one per line feed and one per tab ([`InputHandler.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/common/InputHandler.ts#L550-L551)). The manager collects them and appends them to the region's text on the same once-a-second tick ([L139-L158](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L139-L158), [L202-L208](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L202-L208)).
- After about 20 line feeds it stops collecting and appends "Too much output to announce, navigate to rows manually to read" ([L15](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L15), [L151-L156](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L151-L156)).
- The region is emptied, and the count reset, in two cases only: a key event that xterm.js handled, and its text field losing focus ([L112-L116](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L112-L116), [L160-L171](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L160-L171)).
- A typed character is remembered so that its echo from the session is not announced a second time ([L41-L50](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts#L41-L50)). The memory is fed by the same handled-key event.

**Typing.** In this mode xterm.js stops cancelling key events (unless Ctrl or Alt is held), so that the character lands in the text field and the screen reader reads it from there ([`CoreBrowserTerminal.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/CoreBrowserTerminal.ts#L1094-L1100)). The field is emptied on Enter, Ctrl+C and blur. The alternative `insertText` input path, used by emoji keyboards, is switched off in this mode ([L1196](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/CoreBrowserTerminal.ts#L1196)). (read, source)

The pull request that introduced the mode states its scope: it targets NVDA on Windows, reads command output "up to 20 rows", and lists as known issues that deleted characters are not read and shell history recalled with the arrow keys is sometimes not read ([pull request 1182](https://github.com/xtermjs/xterm.js/pull/1182)). (read, docs)

### What it costs

- One event per printed code point while the mode is on, in the parser's inner loop. (read, source)
- A rewrite of every changed row's text and two attributes, at most once a second. (read, source)
- A forced layout per row. The width alignment reads `getBoundingClientRect()` for each row between writes. An open issue counts 139 to 141 layouts for one resize of a 46-row terminal and 47 for one refresh, against 1 or 2 with the mode off, on 6.0.0 in headless Chromium ([issue 6364](https://github.com/xtermjs/xterm.js/issues/6364); a fix is proposed in [pull request 6365](https://github.com/xtermjs/xterm.js/pull/6365), open). (reported)
- On a phone the on-screen keyboard resizes the terminal each time it opens or closes (see the earlier note on `visualViewport`), so that per-row cost is paid on each. (inferred)
- Unbounded growth for output without line feeds; see the next section. (read, source; reported)
- The mode was made opt-in "so we can avoid all the DOM manipulation when we don't need it for performance reasons" ([pull request 1182](https://github.com/xtermjs/xterm.js/pull/1182)). (read, docs)

### Known gaps

| Gap | Evidence | Mark |
| --- | --- | --- |
| Output that positions the cursor is announced in print order, not screen order. A full-screen application's redraw arrives as a stream of fragments. | The event fires inside `print`, per code point, with no position ([`InputHandler.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/common/InputHandler.ts#L550-L551)). | read (source), inferred |
| Output without line feeds never reaches the 20-line limit, so the live region grows until a key or blur. A recording of a full-screen application grew it to 977,000 characters and stalled the main thread for 9.9 seconds. | [Pull request 6199](https://github.com/xtermjs/xterm.js/pull/6199), open; the limit counts only `\n` in 6.0.0. | read (source), reported |
| The region is not emptied after it is announced, so a user browsing the page meets the output a second time. | [Issue 5382](https://github.com/xtermjs/xterm.js/issues/5382), open, reported with JAWS, NVDA and macOS VoiceOver on 4.19.0. | reported |
| Always assertive: every announcement interrupts speech. No option for polite. | [Issue 6332](https://github.com/xtermjs/xterm.js/issues/6332), open. | read (source), reported |
| Moving along the input line with the arrow keys, or deleting, announces nothing. The maintainer's reason: the page cannot know what the prompt is. VS Code solves it with shell integration. | [Issue 3542](https://github.com/xtermjs/xterm.js/issues/3542), open; [issue 1960](https://github.com/xtermjs/xterm.js/issues/1960). | read (docs) |
| macOS VoiceOver "rarely reads command output"; short output is missed, and a delay before the output makes it read. A maintainer: "I was mainly targeting NVDA". | [Issue 3247](https://github.com/xtermjs/xterm.js/issues/3247), reports from 4.10 to 5.1.0, closed in 2023. | reported |
| Text inserted through the macOS accessibility interface (dictation tools) is dropped except for one character. | [Issue 6185](https://github.com/xtermjs/xterm.js/issues/6185), open, on 6.0.0. | reported |
| Browser shortcuts are no longer suppressed for plain keys, because key events are not cancelled. | [Issue 4269](https://github.com/xtermjs/xterm.js/issues/4269); the source still skips the cancel. | read (source) |
| Link providers did not work with the mode on in 5.1.0; a maintainer called it "a known technical restriction". | [Issue 4490](https://github.com/xtermjs/xterm.js/issues/4490). Not rechecked on 6.0.0. | reported |
| The overlay could block the scrollbar; JupyterLab still gives this as its reason for defaulting the mode off. | [Issue 2757](https://github.com/xtermjs/xterm.js/issues/2757); [JupyterLab `tokens.ts`](https://github.com/jupyterlab/jupyterlab/blob/990c2add91eb8810bd0dd267a01eb8648fb719cd/packages/terminal/src/tokens.ts#L165). 6.0.0 has a new scrollbar; not rechecked. | reported |
| A selection that maps to no cells throws. | [Issue 6215](https://github.com/xtermjs/xterm.js/issues/6215), open. | reported |

A maintainer also asked in 2021 whether truncating output means the support "is basically broken for blocking output devices" such as braille displays, and got no answer ([issue 3374](https://github.com/xtermjs/xterm.js/issues/3374)). (read, docs)

### On a phone

- Nothing in xterm.js's source or typings names TalkBack or VoiceOver on iOS (the only screen readers named are NVDA, macOS VoiceOver and, in one comment, ChromeVox). A search of its issue tracker for either finds no issue. The earlier note records the maintainers calling mobile a blind spot. (read, docs)
- The helper text field is far off-screen with no size. Desktop screen readers reach it with Tab. Whether touch exploration can find it was not established; Apple's guide describes selecting a text field and double-tapping to get the keyboard ([iPhone User Guide](https://support.apple.com/guide/iphone/use-the-onscreen-keyboard-iph3e2e3d1d/ios)), which needs something to touch. (read, docs; inferred)
- The row list has real on-screen boxes, so touch exploration should land on rows. Scrolling into scrollback depends on DOM focus events, which a phone screen reader's own cursor may not produce. (inferred)
- Chrome on Android does not mark live regions for TalkBack; it sends its own announcement event when a live region changes, to stop TalkBack reading the whole region ([Chromium accessibility documentation](https://chromium.googlesource.com/chromium/src/+/main/docs/accessibility/browser/android.md)). How that treats a region whose single text node keeps growing was not established. (read, docs)

### What the web view's own design changes

The web view owns its text field and, per the earlier note, would set `disableStdin`. Read against the source, that has these effects with `screenReaderMode` on:

- **The live region is never emptied.** Keys go to the web view's field, so xterm.js handles no key event and its field never gains or loses focus. After 20 line feeds the region stops for the rest of the session. `Terminal.input()` does not count as a key ([`CoreTerminal.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/common/CoreTerminal.ts#L166-L168)). The public interface has no call to empty it; switching the option off and on rebuilds it. (read, source; inferred)
- **Echo is announced.** The echo memory is never fed, so each typed character comes back through the assertive region as well as through whatever the screen reader says for the key. (inferred)
- **Two text fields are exposed.** xterm.js's helper field stays a tab stop named "Terminal input" beside the web view's own. `Terminal.textarea` is public, so the page can take it out of the tab order and hide it. (read, source; inferred)
- **The public events are enough to build a replacement.** `onLineFeed`, `onWriteParsed`, `onRender`, `onCursorMove`, `onScroll` and the buffer are public; the per-character accessibility events are not ([typings](https://github.com/xtermjs/xterm.js/blob/6.0.0/typings/xterm.d.ts#L934-L990)). (read, source)

So the row list can be used as it is, but the live region cannot serve the web view unchanged.

## Screen readers and a live region

### What the specification promises

- `aria-live="assertive"`: assistive technologies "will immediately notify the user, and could potentially clear the speech queue of previous updates". `polite`: they "will notify users of updates but generally do not interrupt the current task". The values are "a strong suggestion"; the screen reader or the user may override them ([WAI-ARIA 1.2, `aria-live`](https://www.w3.org/TR/wai-aria-1.2/#aria-live)). (read, docs)
- `role="log"` is the role written for this kind of content: "new information is added in meaningful order and old information may disappear", new information "only to the end of the log", implicitly polite ([`log`](https://www.w3.org/TR/wai-aria-1.2/#log)). That describes scrolling output. It does not describe a screen that is rewritten in place. (read, docs; inferred)
- By default only additions and text changes are relevant, and only the changed node is presented unless `aria-atomic` is set ([`aria-relevant`](https://www.w3.org/TR/wai-aria-1.2/#aria-relevant), [`aria-atomic`](https://www.w3.org/TR/wai-aria-1.2/#aria-atomic)). xterm.js replaces one text node with a longer one each second; whether a screen reader then speaks the whole text or the addition is not something the specification settles. (read, docs; inferred)
- No source read here describes a way for a page to learn that a screen reader is running. A maintainer suggests detection "if possible on your platform" ([pull request 5885](https://github.com/xtermjs/xterm.js/pull/5885)); VS Code, a desktop program, detects one and otherwise offers a command and a setting. (read, docs)

### NVDA

From the [NVDA 2026.3.2 user guide](https://download.nvaccess.org/documentation/userGuide.html). (read, docs)

- Web pages are read in **browse mode**, a flat copy navigated with the arrow keys, in which single letters jump between element types (`h` heading, `l` list, `i` list item, `e` edit field, `b` button). In **focus mode** "almost all keys are passed to the control". NVDA enters focus mode when the user tabs to or clicks a control that needs it, and Escape leaves it when it was entered that way.
- So with focus in a terminal's text field, typing reaches the page, and the reading keys do not read. To read the row list the user leaves focus mode. This is the workflow xterm.js's steps for reproducing issue 5382 describe. (inferred from the guide and the issue)
- `NVDA+5` toggles "the announcement of new content in particular objects such as terminals"; live regions are also reported in braille, by an option that is on by default; versions up to 2023.1 reported them in speech only.
- NVDA's own terminal handling (diffing new text, reviewing the whole buffer) is described for the Windows Console and Windows Terminal. Nothing in the guide applies it to a terminal in a web page.
- Where a page region has the `application` role, NVDA reports "application" and the user presses Enter to interact with it.

### JAWS

Freedom Scientific's support site refused automated reading, so only a 2018 [quick start guide](https://www.freedomscientific.com/Content/Documents/Manuals/JAWS/JAWS-Quick-Start-Guide.pdf) was read. (read, docs)

- JAWS reads web pages with its **Virtual Cursor**. Moving into a form control turns on **Forms Mode**, in which the user can "simply type in edit fields"; this "Auto Forms Mode" is on by default, and `NUM PAD PLUS` leaves it.
- The guide lists a keystroke named "ARIA Live Region Text Filter". It does not describe how live regions are spoken.
- Reports in xterm.js's tracker: JAWS read command output where macOS VoiceOver did not ([issue 3247](https://github.com/xtermjs/xterm.js/issues/3247)), and reads the live region's leftover text when browsing ([issue 5382](https://github.com/xtermjs/xterm.js/issues/5382)). (reported)

### VoiceOver on macOS

- xterm.js names it as supported, but its maintainer targeted NVDA, and the one long-running report says output is often not read ([issue 3247](https://github.com/xtermjs/xterm.js/issues/3247)). (read, docs; reported)
- VS Code lists VoiceOver among the screen readers it is tested with ([VS Code accessibility](https://code.visualstudio.com/docs/configure/accessibility/accessibility)). (read, docs)
- No Apple document on how VoiceOver speaks web live regions was read.

### VoiceOver on iOS

From the iPhone User Guide. (read, docs)

- A text field is used by selecting it and double-tapping: "The insertion point and the onscreen keyboard appear."
- Typing echo comes from the keyboard, not the field. In standard typing "VoiceOver speaks the key when it's selected, and again when the character is entered"; in touch typing it speaks each key as it is touched. Direct Touch typing turns VoiceOver off for the keyboard only.
- The rotor moves the insertion point by character, word or line within the field's text ([onscreen keyboard](https://support.apple.com/guide/iphone/use-the-onscreen-keyboard-iph3e2e3d1d/ios)).
- No Apple document on how VoiceOver on iOS speaks web live regions was read, and no report about xterm.js with it was found.

### TalkBack

- Chrome sends its own announcement for a changed live region, as above. (read, docs)
- With a hardware keyboard, TalkBack's modifier is "the Alt or Action key" in the default keymap and the Action key (the Windows or Command key) in the enhanced one; modifier plus Left or Right moves between items ([Android Accessibility Help](https://support.google.com/accessibility/android/answer/6110948?hl=en)). (read, docs)
- No report about xterm.js with TalkBack was found.

### What comparable terminals do

**VS Code** (xterm.js, same maintainers). (read, source and docs)

- It sets `screenReaderMode` only while its own screen-reader mode is on ([`terminalInstance.ts`](https://github.com/microsoft/vscode/blob/58f8560302fdd9af4a0e09c188bc94bac31df221/src/vs/workbench/contrib/terminal/browser/terminalInstance.ts#L2052-L2054)). That mode comes from the `editor.accessibilitySupport` setting (`auto`, `on`, `off`) or a toggle command ([documentation](https://code.visualstudio.com/docs/configure/accessibility/accessibility)).
- When the mode is off, the terminal's text field label itself says how to turn it on ([`terminalInstance.ts`](https://github.com/microsoft/vscode/blob/58f8560302fdd9af4a0e09c188bc94bac31df221/src/vs/workbench/contrib/terminal/browser/terminalInstance.ts#L2167-L2185)).
- Reading is done in the **terminal accessible view**: the buffer's lines joined into plain text and shown in a read-only editor, opened with a key (`Alt+F2`), with commands to jump between shell commands ([`terminalAccessibleBufferProvider.ts`](https://github.com/microsoft/vscode/blob/58f8560302fdd9af4a0e09c188bc94bac31df221/src/vs/workbench/contrib/terminalContrib/accessibility/browser/terminalAccessibleBufferProvider.ts#L74-L77)). The help text calls it the command that "enables screen readers to read terminal contents". A setting moves focus there whenever a command runs.
- The maintainers first put this view inside xterm.js, then moved it to VS Code because "it was getting too complicated to allow an embedder to implement this properly", and said of the row list "We don't actually want it exposed to the user at all in VS Code" ([issue 4503](https://github.com/xtermjs/xterm.js/issues/4503)).
- The input line is made readable by copying the shell's prompt text into the text field, which needs shell integration ([`textAreaSyncAddon.ts`](https://github.com/microsoft/vscode/blob/58f8560302fdd9af4a0e09c188bc94bac31df221/src/vs/workbench/contrib/terminalContrib/accessibility/browser/textAreaSyncAddon.ts#L58-L70)).
- It also offers a minimum contrast setting (`terminal.integrated.minimumContrastRatio`, "a number between 1 and 21"), and plays a sound for a command's success or failure when the user moves to that command in the accessible view.

**ttyd** (xterm.js 5.5). It has no accessibility code of its own. Any xterm.js option can be set from the command line or the URL, so `screenReaderMode=true` works that way; nothing documents it ([`index.ts`](https://github.com/tsl0922/ttyd/blob/2922cb89f518bae4d0fcf4d757a7419638fc71fc/html/src/components/terminal/xterm/index.ts#L309-L335), [client options](https://github.com/tsl0922/ttyd/wiki/Client-Options)). A search of its issue tracker for "screen reader" finds only two dependency updates. (read, source and docs)

**JupyterLab** (xterm.js 6.1 beta). A "Screen Reader Mode" setting passes the option through; it defaults to `false` with the comment "can cause scrollbar mouse interaction issues" ([`tokens.ts`](https://github.com/jupyterlab/jupyterlab/blob/990c2add91eb8810bd0dd267a01eb8648fb719cd/packages/terminal/src/tokens.ts#L165), [`plugin.json`](https://github.com/jupyterlab/jupyterlab/blob/990c2add91eb8810bd0dd267a01eb8648fb719cd/packages/terminal-extension/schema/plugin.json#L91-L97)). It was first turned on unconditionally in 2019 ([pull request 6359](https://github.com/jupyterlab/jupyterlab/pull/6359)); "Make the terminal accessible" is still open ([issue 6575](https://github.com/jupyterlab/jupyterlab/issues/6575)). (read, source and docs)

### What follows for the web view

These are inferences for the decision ticket, not decisions.

- Session content can be made readable in three separate ways, which can be chosen independently: the row list (xterm.js, visible rows, needs the option), announcements of new output (xterm.js's region does not fit; a web-view-owned `role="log"` or `role="status"` region fed from the buffer would be new code), and a plain-text review view (the planned select and copy box).
- The review view is the only one with precedent as the main reading tool, and the only one that needs nothing from xterm.js beyond the buffer.
- Turning the option on for everyone costs every user the per-character and per-row work. VS Code and JupyterLab both make it a switch.
- A full-screen application (an editor, a pager, a coding agent's interface) is not made readable by any of the three as speech; the review view at least gives its current screen as text.

## WCAG 2.2 and the HTML parts

WCAG conformance is claimed per page at a level; level AA includes level A ([conformance](https://www.w3.org/TR/WCAG22/#conformance)). The criteria below are the ones that bear on the parts the ticket names. The first three columns are read from [WCAG 2.2](https://www.w3.org/TR/WCAG22/); the last column is this note's reading of the web view as decided in [Shape the web view's mobile controls and HTML interface](https://github.com/jackgeek/climon2/issues/241) and [Shape the web view's layout in a desktop browser](https://github.com/jackgeek/climon2/issues/916), and is inferred.

| Criterion | Level | What it asks | Where it bites |
| --- | --- | --- | --- |
| 1.3.4 Orientation | AA | No restriction to portrait or landscape unless essential. | The phone layout in landscape, where the key row and keyboard leave little height. |
| 1.4.1 Use of Color | A | Colour is not the only visual means of conveying information. | The sidebar rail's one coloured dot per session; the session label in the session's colour; an armed modifier shown by colour. |
| 1.4.3 Contrast (Minimum) | AA | Text 4.5:1; large text 3:1. | All chrome text. A label drawn in a user-chosen session colour can fall below it. |
| 1.4.4 Resize Text | AA | Text can be resized to 200% without assistive technology and without loss of content or function. | The viewport tag must not block zoom; the layout must survive it. |
| 1.4.10 Reflow | AA | No loss and no two-way scrolling at 320 CSS pixels wide, except parts that need two-dimensional layout. | Every sheet, dialog and the key row at 320 pixels. A desktop window at 400% zoom is 320 pixels wide and so gets the phone layout. |
| 1.4.11 Non-text Contrast | AA | 3:1 for what identifies a control and its states. | Key outlines, the armed and locked marks, focus rings, the rail's dots. |
| 1.4.12 Text Spacing | AA | No loss when the user raises line, paragraph, letter and word spacing. | Fixed-height rows in sheets, the status strip and toasts with clipped text. |
| 1.4.13 Content on Hover or Focus | AA | Such content is dismissible, hoverable and persistent. | Tooltips on the rail and toolbar, if any. |
| 2.1.1 Keyboard | A | Everything works from a keyboard, without timing. | Every panel in the wide layout; a toast's "jump to its session"; closing a panel (a click outside is not a keyboard action). |
| 2.1.2 No Keyboard Trap | A | Focus can always be moved away by keyboard; a non-standard way out must be told to the user. | The session itself: it takes Tab and Escape, so leaving it needs a stated key. Modals are fine while Escape or a close button works. |
| 2.1.4 Character Key Shortcuts | A | A shortcut of only printable characters can be turned off, remapped, or works only on focus. | Keys after the prefix. They are remappable, and act only with focus in the session. |
| 2.2.1 Timing Adjustable | A | A time limit set by the content can be turned off, adjusted or extended. | Toasts that leave by themselves. The understanding document accepts a vanishing message when the same information can be found another way. |
| 2.2.2 Pause, Stop, Hide | A | Blinking or moving content that starts by itself and lasts over five seconds can be stopped. | A blinking cursor (see below); a spinner or animated status. |
| 2.3.3 Animation from Interactions | AAA | Motion triggered by interaction can be turned off. | Sheets sliding, toasts sliding. Only AAA. |
| 2.4.3 Focus Order | A | Focus order preserves meaning and operation. | A sheet whose search field is at its bottom edge with results above it: visual and DOM order differ. |
| 2.4.7 Focus Visible | AA | A visible keyboard focus indicator exists. | Every control in the wide layout; the phone layout with a hardware keyboard. |
| 2.4.11 Focus Not Obscured (Minimum) | AA, new in 2.2 | A focused control is not entirely hidden by author content. | The key row and status strip above the keyboard; the non-modal annotations drawer; toasts over the toolbar. |
| 2.5.1 Pointer Gestures | A | A path-based or multi-point gesture has a single-pointer alternative. | The swipe along the status strip to switch session. The sessions sheet is the alternative. |
| 2.5.2 Pointer Cancellation | A | No action on the down event, unless essential. | Keys in the key row. Keyboard emulation is named as essential, so acting on the down event is allowed there. |
| 2.5.3 Label in Name | A | A control's accessible name contains its visible label. | Keys labelled with symbols (arrows, `⋯`, `↓ Live`). |
| 2.5.7 Dragging Movements | AA, new in 2.2 | Dragging has a single-pointer alternative, unless the browser provides the dragging. | The one-finger drag that scrolls the session is the web view's own (6.0.0 has no touch scrolling), so it probably counts. `PgUp`, `PgDn` and `↓ Live` are the alternative. |
| 2.5.8 Target Size (Minimum) | AA, new in 2.2 | Targets are 24 by 24 CSS pixels, or spaced so 24-pixel circles do not overlap. | The key row, row `⋯` buttons, the rail's dots, toast close buttons. |
| 2.5.5 Target Size (Enhanced) | AAA | 44 by 44 CSS pixels. | The same, as a stretch goal. |
| 4.1.2 Name, Role, Value | A | Name and role are exposed; states can be read and their changes are notified. | Sticky modifiers; sheet tabs; the selected session; the control state; every icon button. |
| 4.1.3 Status Messages | AA | Status messages are exposed by role or property so they are presented without taking focus. | Toasts, the lost-connection bar, "copied", a pending prefix, a change of control state. |

### Sheets and dialogs

- The modal dialog pattern: focus moves into the dialog when it opens; Tab and Shift+Tab stay inside; Escape closes; focus returns to the control that opened it. The container has `role="dialog"`, `aria-modal="true"` and a name ([APG, modal dialog](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/)). (read, docs)
- "When a modal element is displayed, authors MUST ensure the interface can be controlled using only descendants of the modal element", and should mark the rest inert ([`aria-modal`](https://www.w3.org/TR/wai-aria-1.2/#aria-modal)). A tap outside is therefore not enough: each sheet needs a close control inside it. (read, docs; inferred)
- The HTML `dialog` element's `showModal()` does the inert marking, the initial focus (honouring `autofocus`), the return of focus and the close request without any library ([HTML Standard](https://html.spec.whatwg.org/multipage/interactive-elements.html#the-dialog-element)). The page read did not show the Escape key by name. (read, docs)
- "A properly constructed modal dialog will always pass" Focus Not Obscured. A non-modal overlay "is at risk of failing" where it can cover other focusable items; that is the wide layout's annotations drawer ([understanding 2.4.11](https://www.w3.org/WAI/WCAG22/Understanding/focus-not-obscured-minimum.html)). (read, docs)
- A dialog that takes focus is a change of context, not a status message ([understanding 4.1.3](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html)); opening one needs no live region. (read, docs)

### Toasts and the lost-connection bar

- A status message is a "change in content that is not a change of context" that reports a result, a waiting state, progress or an error. The sufficient techniques are `role="status"` for results and state, `role="alert"` for errors and warnings, `role="log"` for sequential updates ([understanding 4.1.3](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html)). (read, docs)
- `status` is polite and atomic. `alert` is assertive and atomic, for "important, and usually time-sensitive, information", and "authors SHOULD NOT require users to close an alert" ([`status`](https://www.w3.org/TR/wai-aria-1.2/#status), [`alert`](https://www.w3.org/TR/wai-aria-1.2/#alert)). (read, docs)
- Mapped onto the web view: an ordinary toast fits `status`; a session needing attention or a lost connection fits `alert`. A bar that stays while the connection is down is announced once when it appears; its removal says nothing unless a "reconnected" message is added, because removals are not relevant by default. (inferred)
- A toast that can be tapped to jump to its session is a control inside a live region. It needs a keyboard route (2.1.1) and, since it vanishes, the same information elsewhere (2.2.1). The sessions list and the attention jump may already be that. (inferred)
- Toasts are one queue shared between web views ([Define how several web views share one web monitor](https://github.com/jackgeek/climon2/issues/239)); each open page would announce each toast. (inferred)

### The key row

- Size: 24 by 24 CSS pixels is the AA minimum and is not relaxed by zoom; the understanding document adds that "using larger target sizes will help many people" ([understanding 2.5.8](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html)). 44 by 44 is AAA. (read, docs)
- The row holds some 40 keys in one scrolling line. The toolbar pattern gives a row one tab stop with the arrow keys moving inside it, and warns against putting controls that need those arrow keys in it ([APG, toolbar](https://www.w3.org/WAI/ARIA/apg/patterns/toolbar/)). The key row shows only on a touch-primary device, where a screen reader or switch user steps through the keys one at a time. (read, docs; inferred)
- A key scrolled out of view is still in the accessibility tree; focus moving to it must scroll it into view (2.4.11). (inferred)

### The sidebar

- Arrows, Enter, Escape and Delete act on the highlighted row, as in the TUI. That is a composite widget: one tab stop, a role that tells a screen reader to pass the arrow keys (a listbox, or a list of buttons with a roving tab stop), and the current session exposed as a state. Which pattern fits was not researched. (inferred)
- Collapsed to a rail of coloured dots, each dot needs a name (the session's label and status) and must not rely on colour (1.4.1, 1.4.11, 4.1.2). (inferred)

### Contrast

- 4.5:1 for text and 3:1 for control boundaries and states are requirements on the web view's own styles. (read, docs)
- Session content takes its colours from the application. xterm.js has `minimumContrastRatio`, which shifts a cell's foreground until the ratio is met: 1 does nothing (the default), 4.5 is "Minimum for WCAG AA compliance", 7 for AAA ([typings](https://github.com/xtermjs/xterm.js/blob/6.0.0/typings/xterm.d.ts#L197-L207)). VS Code exposes it as a setting. (read, source and docs)
- `forced-colors` and `prefers-contrast` are media queries that report a user's system choice ([Media Queries Level 5](https://www.w3.org/TR/mediaqueries-5/), a Working Draft). xterm.js's stylesheet uses neither. (read, docs and source)

### Reduced motion

- `prefers-reduced-motion: reduce` means the user "prefer[s] an interface that removes or replaces" motion ([Media Queries Level 5](https://www.w3.org/TR/mediaqueries-5/)). WCAG's matching criterion, 2.3.3, is AAA. (read, docs)
- xterm.js's cursor blink is off by default, but session output can turn it on: DECSET 12 sets the `cursorBlink` option ([`InputHandler.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/common/InputHandler.ts#L1909)). The earlier note's list of what the session daemon strips does not include this mode; whether it reaches the web view was not checked. The blink is a CSS animation with no reduced-motion rule ([`DomRenderer.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/renderer/dom/DomRenderer.ts#L190-L227)). Blinking text (SGR 5) is not drawn. Smooth scrolling is off unless `smoothScrollDuration` is set. (read, source)

### Zoom and text size

- A viewport tag must not set `user-scalable=no` or a `maximum-scale` below 2 ([ACT rule b4f0c3](https://www.w3.org/WAI/standards-guidelines/act/rules/b4f0c3/), mapped to 1.4.4 and 1.4.10). Safari on iOS has ignored those settings since iOS 10 ([WebKit blog](https://webkit.org/blog/7367/new-interaction-behaviors-in-ios-10/)); other browsers were not checked. (read, docs)
- "The author's responsibility is to create web content that does not prevent the user agent from scaling" ([understanding 1.4.4](https://www.w3.org/WAI/WCAG22/Understanding/resize-text.html)). (read, docs)
- The web view sizes itself from `visualViewport` (earlier note). Pinch zoom changes the visual viewport too, so a layout that resizes on every `visualViewport` change will react to zoom as if the keyboard had opened. (inferred)
- Browser zoom shrinks the viewport in CSS pixels, so a fitted terminal gets fewer columns and rows, which changes the session's size. The grid itself is arguably content that "require[s] two-dimensional layout", which Reflow exempts; that reading is this note's. (inferred)
- The session's text size is xterm.js's `fontSize` in pixels (default 15; the prototype used 12). The web view's own font size control is what changes it. (read, source)

### What the phone prototype does today

Read from [the prototype](https://github.com/jackgeek/climon2/blob/prototype/web-view-mobile-241/prototypes/web-view-mobile/index.html), which is throwaway. (read, source)

- No `role` or `aria-` attribute anywhere.
- Viewport tag: `maximum-scale=1, user-scalable=no`.
- The typing field is a `<textarea>` at `left: -999px`, 10 pixels square, `opacity: 0`, with no label.
- Keys are at least 42 by 40 CSS pixels with a 5 pixel gap: above 24, below 44.
- An armed modifier takes the accent colour as its background; a locked one adds a bar along its bottom edge.
- No focus styles, no reduced-motion rule, `cursorBlink: true`.
- Keys act on `click`, not on the down event.

## The text field and sticky modifiers

### The field with a screen reader on a phone

- It needs a role and a name: a native `<input>` or `<textarea>` has the role, and xterm.js's own choice of name is "Terminal input" (4.1.2). (read, docs and source)
- It needs a place on screen. VoiceOver's way into a field is to select it and double-tap; a field with no box, or far off-screen, gives touch exploration nothing to select. A visible control that focuses the field would serve the same purpose. (read, docs; inferred)
- It must not be `aria-hidden`: a focused element is exposed whatever that attribute says ([WAI-ARIA 1.2, accessibility tree](https://www.w3.org/TR/wai-aria-1.2/#tree_inclusion)). (read, docs)
- Echo of each key comes from the on-screen keyboard on iOS, so it does not depend on what the field holds. (read, docs)
- Review of what was typed does depend on it. The rotor moves through the field's text. If the page empties the field after every character there is nothing to review; xterm.js keeps the text until Enter, and VS Code mirrors the shell's prompt. climon2 cannot know the prompt, the limit the xterm.js maintainer names in [issue 3542](https://github.com/xtermjs/xterm.js/issues/3542). (read, source and docs; inferred)
- The composer (a multi-line box sent as a paste) is an ordinary text box and has none of these problems. (inferred)
- xterm.js turns off autocorrect, autocapitalise and spellcheck on its field; the prototype does the same. A screen reader announces autocorrect changes, so leaving them off also removes noise. (read, source; inferred)

### With a switch

- iOS Switch Control scans items one at a time and offers "Group Items: Group items for faster navigation" ([iPhone User Guide](https://support.apple.com/guide/iphone/intro-to-switch-control-iph400b2f114/ios)). Android's Switch Access steps through items, or lets the user pick among coloured groups ([Android Accessibility Help](https://support.google.com/accessibility/android/answer/6395627)). (read, docs)
- Both act on what the accessibility tree exposes, so a key that is a real `<button>` with a name is reachable and one that is a styled `<div>` is not. (inferred)
- A row of 40 keys scanned one at a time is slow. Whether `role="group"` or `role="toolbar"` around runs of keys becomes a scanning group on either system was not established. The order of the row, already a setting, decides how far the common keys are. (inferred)
- Gestures have no switch equivalent: the swipe on the strip and the drag to scroll need their tap alternatives. (inferred)
- Sticky modifiers are what make chords possible for a switch user at all, since one switch cannot hold Ctrl and press a letter. (inferred)

### With an external keyboard on a phone

- VoiceOver's modifier is Caps Lock, or Control and Option together. With **Quick Nav** on, the bare arrow keys are VoiceOver commands: Left and Right select the previous and next item, Up and Down move by the rotor, Up and Down together tap. Left and Right together toggle Quick Nav. Esc is listed as "Return to the previous screen" ([iPhone User Guide](https://support.apple.com/guide/iphone/use-voiceover-with-an-external-keyboard-iph6c494dc6/ios)). (read, docs)
- With Full Keyboard Access on, Tab and Shift-Tab move focus and Space activates the focused item ([iPhone User Guide](https://support.apple.com/guide/iphone/control-iphone-with-an-external-keyboard-ipha4375873f/ios)). (read, docs)
- TalkBack's default modifier is Alt or the Action key. (read, docs)
- So the keys a terminal needs most (arrows, Esc, Tab, Alt chords, Ctrl+Option chords) are the ones these tools claim. Which of them still reach a focused web text field in each state was not established. The key row's Esc, Tab, arrow and modifier keys are a route that does not depend on the answer, but the key row shows only on a touch-primary device; a phone with a keyboard attached is still one by the `(pointer: coarse) and (hover: none)` test. (inferred)

### Desktop screen readers

- Typing reaches the page only in NVDA's focus mode or JAWS's forms mode, entered by tabbing to or clicking the field. A text field does that by itself; a session area that is not a text field would need `role="application"`, which asks assistive technology to "switch to a mode that passes most or all standard input events through" ([`application`](https://www.w3.org/TR/wai-aria-1.2/#application)). (read, docs)
- Inside an `application`, static text is not readable unless it is tied to a focusable element (same section). The role is a poor fit for anything that must also be read. (read, docs)
- NVDA's Escape leaves an automatically entered focus mode. Whether that Escape also reaches the page was not established. (read, docs)

### Sticky modifiers

- The cycle decided for the web view (one tap arms for the next key, a second locks, a third releases) is the cycle of Windows StickyKeys: "Pressing a modifier key once *latches* the key down until the user presses a non-modifier key or clicks a mouse button. Pressing a modifier key twice *locks* the key until the user presses the key a third time." Windows can play a sound "when the user latches, locks, or releases modifier keys" ([Win32 `STICKYKEYS`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-stickykeys)). (read, docs)
- A toggle button exposes its state with `aria-pressed`, `true` or `false`, and "it is critical the label on a toggle does not change when its state changes" ([APG, button](https://www.w3.org/WAI/ARIA/apg/patterns/button/)). The third value, `mixed`, means that several controlled items disagree ([`aria-pressed`](https://www.w3.org/TR/wai-aria-1.2/#aria-pressed)); it does not mean "locked". (read, docs)
- So armed and locked cannot both be told apart by `aria-pressed` alone. The difference has to go in the name or description ("Ctrl, locked"), or in an announcement. (inferred)
- 4.1.2 asks that "notification of changes" to states is available. An armed modifier is released by the next key, which is not an action on the button, so nothing tells a screen reader user unless the web view announces it or the user goes back to look. A status message is the mechanism (4.1.3). (read, docs; inferred)
- An armed modifier also applies to the next key from the on-screen keyboard, where the screen reader will speak the plain letter. (inferred)
- The visible state needs more than colour (1.4.1) and 3:1 against its surroundings (1.4.11). The prototype's locked mark has a shape; its armed mark is colour only. (read, docs and source)
- A hardware keyboard has real modifiers, and the operating system's own sticky keys already work there; the on-screen ones are for touch. (inferred)

## Unverified

Nothing in this note was run. Beyond that:

- **Every statement about what a screen reader speaks.** In particular: what NVDA, JAWS, VoiceOver and TalkBack say when xterm.js appends to its assertive region once a second; whether they speak the addition or the whole text; whether assertive output interrupts key echo.
- **xterm.js screen reader mode on any phone.** Whether touch exploration reaches the row list and the off-screen text field; whether moving a phone screen reader's cursor fires the DOM focus events that scroll the list; whether the region is announced at all by VoiceOver on iOS.
- **The effect of a page-owned text field on the mode.** The claim that the live region goes quiet after 20 lines and that echo is announced is read from 6.0.0's source, not observed.
- **The cost on a phone.** The layout counts are one reporter's, in headless Chromium on a desktop. The freeze with a full-screen application is one pull request's recording.
- **Which keys reach a web page** with VoiceOver (Quick Nav on and off), Full Keyboard Access, TalkBack (either keymap), NVDA focus mode and JAWS forms mode: Esc, Tab, the arrows, and chords with Ctrl, Alt and Option.
- **JAWS.** Only a 2018 quick start guide was read; the vendor's support pages refused automated reading. How current JAWS treats live regions and `role="application"` is not established from its own documents.
- **Apple and Google documents on web live regions.** None was found for VoiceOver (either system) or TalkBack; the one mobile fact is Chromium's developer document.
- **Whether a page can detect a screen reader.** No interface for it appeared in anything read; its absence was not confirmed against a specification.
- **Whether ARIA grouping becomes a scanning group** in iOS Switch Control or Android Switch Access.
- **Whether Android Chrome, Firefox for Android and Samsung Internet honour `user-scalable=no`.** Only Safari's behaviour was read.
- **How pinch zoom and browser zoom interact with sizing from `visualViewport`** and with the session's size.
- **Issues not rechecked on 6.0.0:** links with the mode on, the scrollbar under the overlay, and VoiceOver on macOS missing output. Their last reports are from 5.1.0 or earlier.
- **The `dialog` element's Escape handling** by name, and browser support for `inert` and `showModal()` on the phones the web view targets.
- **Text spacing (1.4.12) and the DOM renderer.** A user style that changes letter spacing may break the cell grid; not examined.
- **The sidebar's widget pattern** (listbox or otherwise) was not researched.
- **Level AAA criteria** other than the two named, and criteria for parts the ticket does not name (pairing and sign-in fall under 3.3.8 Accessible Authentication), were not examined.
- WCAG understanding documents and the APG are informative, not normative. Section anchors are as fetched on 2026-12-14.

## Sources

- xterm.js 6.0.0: [`AccessibilityManager.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/AccessibilityManager.ts), [`CoreBrowserTerminal.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/CoreBrowserTerminal.ts), [`InputHandler.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/common/InputHandler.ts), [`DomRenderer.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/renderer/dom/DomRenderer.ts), [`TimeBasedDebouncer.ts`](https://github.com/xtermjs/xterm.js/blob/6.0.0/src/browser/TimeBasedDebouncer.ts), [`xterm.css`](https://github.com/xtermjs/xterm.js/blob/6.0.0/css/xterm.css), [typings](https://github.com/xtermjs/xterm.js/blob/6.0.0/typings/xterm.d.ts).
- xterm.js issues and pull requests: [1182](https://github.com/xtermjs/xterm.js/pull/1182), [1960](https://github.com/xtermjs/xterm.js/issues/1960), [2757](https://github.com/xtermjs/xterm.js/issues/2757), [3247](https://github.com/xtermjs/xterm.js/issues/3247), [3374](https://github.com/xtermjs/xterm.js/issues/3374), [3542](https://github.com/xtermjs/xterm.js/issues/3542), [4269](https://github.com/xtermjs/xterm.js/issues/4269), [4490](https://github.com/xtermjs/xterm.js/issues/4490), [4503](https://github.com/xtermjs/xterm.js/issues/4503), [5382](https://github.com/xtermjs/xterm.js/issues/5382), [5885](https://github.com/xtermjs/xterm.js/pull/5885), [6185](https://github.com/xtermjs/xterm.js/issues/6185), [6199](https://github.com/xtermjs/xterm.js/pull/6199), [6215](https://github.com/xtermjs/xterm.js/issues/6215), [6332](https://github.com/xtermjs/xterm.js/issues/6332), [6364](https://github.com/xtermjs/xterm.js/issues/6364), [6365](https://github.com/xtermjs/xterm.js/pull/6365).
- VS Code: [accessibility documentation](https://code.visualstudio.com/docs/configure/accessibility/accessibility); source under [`terminalContrib/accessibility`](https://github.com/microsoft/vscode/tree/58f8560302fdd9af4a0e09c188bc94bac31df221/src/vs/workbench/contrib/terminalContrib/accessibility) and [`terminalInstance.ts`](https://github.com/microsoft/vscode/blob/58f8560302fdd9af4a0e09c188bc94bac31df221/src/vs/workbench/contrib/terminal/browser/terminalInstance.ts).
- ttyd: [`index.ts`](https://github.com/tsl0922/ttyd/blob/2922cb89f518bae4d0fcf4d757a7419638fc71fc/html/src/components/terminal/xterm/index.ts), [client options](https://github.com/tsl0922/ttyd/wiki/Client-Options). JupyterLab: [`tokens.ts`](https://github.com/jupyterlab/jupyterlab/blob/990c2add91eb8810bd0dd267a01eb8648fb719cd/packages/terminal/src/tokens.ts), [`plugin.json`](https://github.com/jupyterlab/jupyterlab/blob/990c2add91eb8810bd0dd267a01eb8648fb719cd/packages/terminal-extension/schema/plugin.json), [pull request 6359](https://github.com/jupyterlab/jupyterlab/pull/6359), [issue 6575](https://github.com/jupyterlab/jupyterlab/issues/6575).
- W3C: [WCAG 2.2](https://www.w3.org/TR/WCAG22/) and its understanding documents for [1.4.4](https://www.w3.org/WAI/WCAG22/Understanding/resize-text.html), [2.1.4](https://www.w3.org/WAI/WCAG22/Understanding/character-key-shortcuts.html), [2.2.1](https://www.w3.org/WAI/WCAG22/Understanding/timing-adjustable.html), [2.4.11](https://www.w3.org/WAI/WCAG22/Understanding/focus-not-obscured-minimum.html), [2.5.1](https://www.w3.org/WAI/WCAG22/Understanding/pointer-gestures.html), [2.5.2](https://www.w3.org/WAI/WCAG22/Understanding/pointer-cancellation.html), [2.5.7](https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html), [2.5.8](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html) and [4.1.3](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html); [WAI-ARIA 1.2](https://www.w3.org/TR/wai-aria-1.2/); the APG patterns for [modal dialog](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/), [button](https://www.w3.org/WAI/ARIA/apg/patterns/button/) and [toolbar](https://www.w3.org/WAI/ARIA/apg/patterns/toolbar/); [ACT rule b4f0c3](https://www.w3.org/WAI/standards-guidelines/act/rules/b4f0c3/); [Media Queries Level 5](https://www.w3.org/TR/mediaqueries-5/).
- WHATWG: [HTML Standard, the `dialog` element](https://html.spec.whatwg.org/multipage/interactive-elements.html#the-dialog-element).
- NV Access: [NVDA 2026.3.2 user guide](https://download.nvaccess.org/documentation/userGuide.html).
- Freedom Scientific: [JAWS quick start guide](https://www.freedomscientific.com/Content/Documents/Manuals/JAWS/JAWS-Quick-Start-Guide.pdf) (2018).
- Apple, iPhone User Guide: [onscreen keyboard with VoiceOver](https://support.apple.com/guide/iphone/use-the-onscreen-keyboard-iph3e2e3d1d/ios), [VoiceOver with an external keyboard](https://support.apple.com/guide/iphone/use-voiceover-with-an-external-keyboard-iph6c494dc6/ios), [Switch Control](https://support.apple.com/guide/iphone/intro-to-switch-control-iph400b2f114/ios), [Full Keyboard Access](https://support.apple.com/guide/iphone/control-iphone-with-an-external-keyboard-ipha4375873f/ios).
- Google: [TalkBack keyboard shortcuts](https://support.google.com/accessibility/android/answer/6110948?hl=en), [Switch Access tips](https://support.google.com/accessibility/android/answer/6395627), [Chromium, accessibility on Android](https://chromium.googlesource.com/chromium/src/+/main/docs/accessibility/browser/android.md).
- Microsoft: [Win32 `STICKYKEYS`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-stickykeys).
- WebKit: [New Interaction Behaviors in iOS 10](https://webkit.org/blog/7367/new-interaction-behaviors-in-ios-10/).
