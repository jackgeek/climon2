# Which keys a web page can take from the browser

This note answers one question for the monitor's default key bindings, which must work the same in a terminal and, later, in a browser running an xterm.js-style terminal. The question is which modifier+key combinations a page can receive and `preventDefault()`, and which ones the browser or OS keeps for itself. It covers Chrome, Edge and other Chromium browsers, Firefox and Safari on Windows, Linux and macOS, in three contexts:

- **(a) Tab:** an ordinary browser tab.
- **(b) App:** an installed PWA or standalone app window.
- **(c) Lock:** fullscreen with keyboard lock.

Terminal-side behaviour (what legacy and kitty encodings send, which terminals take which keys) is on branch `research/monitor-ui-terminals` in `docs/research/monitor-ui-terminals.md`. It is not repeated here.

Sources were read on 2026-11-30 at these revisions. Links are pinned to them.

| Project | Revision |
|---|---|
| Chromium | [`bdcf71f`](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee) (main) |
| Firefox | [`7de980e`](https://github.com/mozilla-firefox/firefox/tree/7de980e71adb1c292815c0c307fe6d58903f5698) (main) |
| WebKit | [`45810c5`](https://github.com/WebKit/WebKit/tree/45810c5a1bc4cdeda610138a1a3bcbc66e4b852c) (main) |
| xterm.js | [`196f7bc`](https://github.com/xtermjs/xterm.js/tree/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b) (master) |
| VS Code | [`9f04a01`](https://github.com/microsoft/vscode/tree/9f04a0193e2883b3cb6e8091b6eeb7ee9d519c5b) (main) |
| MDN browser-compat-data | [`0ba37c4`](https://github.com/mdn/browser-compat-data/tree/0ba37c4a2a69e9c6f103bb69a7802d5a058a99c5) |

Safari and Edge are closed source. Safari claims rest on Apple's documentation, on WebKit (the engine Safari embeds), and on one Mozilla engineer's 2016 survey. Edge claims rest on Chromium plus Microsoft's shortcut page. Nothing was run in a real browser. Open items are listed under [Unverified](#unverified).

## Summary

1. **In an ordinary tab, very few keys are truly reserved.** For most browser shortcuts (Ctrl+S, Ctrl+F, Ctrl+L, Ctrl+R, F5, F12…), the page gets the keydown first and the browser acts only if the page did not call `preventDefault()`. The reserved keys, which the page cannot stop, are:
   - **Chromium:** close tab or window, new tab, new window, new incognito window, restore tab, next/previous tab, cycle tabs, and quit. That is Ctrl+W, Ctrl+Shift+W, Ctrl+F4, Alt+F4, Ctrl+T, Ctrl+N, Ctrl+Shift+N, Ctrl+Shift+T, Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageUp and Ctrl+PageDown. On macOS the same commands use their Cmd keys, plus Cmd+Q; Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageUp and Ctrl+PageDown stay Ctrl.
   - **Firefox:** Ctrl+N, Ctrl+T, Ctrl+W, Ctrl+Shift+W, Ctrl+Shift+P, and quit (Ctrl+Q on Linux, Ctrl+Shift+Q on Windows, Cmd+Q on macOS). Its tab code also switches tabs on Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageUp and Ctrl+PageDown whatever the page does.
   - **Safari (macOS):** Cmd+N, Cmd+W, Cmd+Q, Cmd+T, Ctrl+Tab and Ctrl+Shift+Tab, and probably Cmd+R and Cmd+L. This rests on a 2016 survey and is not verified.
2. **Chromium app windows (PWAs) reserve nothing.** Every key, Ctrl+W and Ctrl+Tab included, goes to the page first. Only OS-level shortcuts are kept.
3. **In fullscreen, Chromium also gives the page its reserved keys, even without keyboard lock.** Only quit and the fullscreen toggle stay reserved. Keyboard lock (`navigator.keyboard.lock()`, Chromium only) adds Escape (exit becomes a 1.5 s hold) and OS keys such as Alt+Tab where the OS allows. Firefox 151 added `requestFullscreen({keyboardLock: "browser"})`. It forwards its reserved keys except the fullscreen toggle, and makes Escape a long press. Safari's implementation is off by default in WebKit main, despite MDN listing Safari 26.4.
4. **The monitor's current defaults include three keys that ordinary tabs cannot receive in Chrome or Firefox:** Ctrl+T (take control), Ctrl+PageDown and Ctrl+PageUp (next and previous session). Ctrl+], Ctrl+S, Ctrl+Shift+S, Ctrl+Y and Ctrl+R are receivable everywhere.
5. **Proposed safe set** (Ctrl+letter, distinct in legacy encoding, preventable in a tab on all three browsers and OSes): **Ctrl+A, B, E, F, G, K, L, O, P, R, S, U, V, X, Y**, plus **Ctrl+]**, **Ctrl+^** and **Ctrl+_**. Ctrl+A, Ctrl+V and Ctrl+X are receivable but are the browser's select-all, paste and cut, so a page that takes them loses clipboard paste. Excluded: **T, N, W** (reserved in Chrome and Firefox) and **Q** (reserved quit in Firefox on Linux). See [Proposed safe set](#proposed-safe-set).

## How each browser decides

### Chromium (Chrome, Edge, Brave, Opera…)

On Windows and Linux, each keydown passes through `BrowserView::PreHandleKeyboardEvent` before it reaches the page ([`browser_view.cc` L3095-L3175](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/views/frame/browser_view.cc#3095)):

- **App windows:** if the window is `TYPE_APP` or `TYPE_APP_POPUP`, the function returns `NOT_HANDLED`: "Let all keys fall through to a v1 app's web content, even accelerators".
- **Reserved commands:** if the key maps to a browser command and `IsReservedCommandOrKey` says it is reserved, the browser runs it and the page never sees the key.
- **Everything else:** a non-reserved browser shortcut returns `NOT_HANDLED_IS_SHORTCUT`. The renderer gets the keydown first, and the browser runs the command only if the page did not consume it. The code's example is "a non-reserved browser shortcut (e.g. Ctrl+f)".

`IsReservedCommandOrKey` ([`browser_command_controller.cc` L371-L430](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/browser_command_controller.cc#371)):

- Returns false for app windows: "In Apps mode, no keys are reserved."
- In fullscreen, returns true only for `IDC_EXIT` and `IDC_FULLSCREEN`: "In fullscreen, all commands except for IDC_FULLSCREEN and IDC_EXIT should be delivered to the web page" (crbug.com/40501396). On macOS this applies only when the toolbar is hidden. With the toolbar showing, the normal list applies and `IDC_FULLSCREEN` is also reserved.
- On Linux, returns false if the key is bound as a GTK text-editing key.
- Otherwise defers to `IsReservedCommand`.

`IsReservedCommand` checks `kReservedCommandIds` ([`accelerator_table.cc` L348-L361](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#348)): `IDC_CLOSE_TAB`, `IDC_CLOSE_WINDOW`, `IDC_NEW_INCOGNITO_WINDOW`, `IDC_NEW_ISOLATED_WINDOW`, `IDC_NEW_TAB`, `IDC_NEW_WINDOW`, `IDC_RESTORE_TAB`, `IDC_SELECT_NEXT_TAB`, `IDC_SELECT_PREVIOUS_TAB`, `IDC_CYCLE_TO_NEXT_TAB`, `IDC_CYCLE_TO_PREV_TAB` and `IDC_EXIT`.

The Windows and Linux keys for those commands come from `kAcceleratorMap` in the same file ([L44-L136](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#44)):

- Ctrl+W, and Ctrl+F4 at [L115](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#115): close tab.
- Ctrl+Shift+W, and Alt+F4 at L116: close window.
- Ctrl+T: new tab.
- Ctrl+N: new window.
- Ctrl+Shift+N: incognito window.
- Ctrl+Shift+T: restore tab.
- Ctrl+Tab and Ctrl+Shift+Tab: cycle tabs.
- Ctrl+PageDown and Ctrl+PageUp: next and previous tab.

The table has no Ctrl+Q on Windows or Linux; it binds Ctrl+Q to `IDC_EXIT` only on Android (L306).

Chromium's non-reserved Windows and Linux bindings, which the page can override, are in the same tables:

- **Ctrl+letter:** Ctrl+D bookmark, Ctrl+F find, Ctrl+G find next, Ctrl+L location, Ctrl+O open file, Ctrl+P print, Ctrl+R reload, Ctrl+S save page, Ctrl+E and Ctrl+K search, Ctrl+J downloads, Ctrl+H history, Ctrl+U view source.
- **Ctrl+digit and zoom:** Ctrl+1 to Ctrl+9 select tab; Ctrl+- , Ctrl+= and Ctrl+0 zoom.
- **Alt:** Alt+D location; Alt+E and Alt+F app menu; Alt+Left and Alt+Right history; Alt+Home home. On Linux only, Alt+1 to Alt+9 select tab ([L258-L279](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#258)).
- **F-keys:** F1 help, F3 find, F5 reload, F6 pane, F7 caret browsing, F10 menu, F11 fullscreen, F12 DevTools.
- **Ctrl+Shift+letter:** Ctrl+Shift+I, J and C DevTools; Ctrl+Shift+B bookmarks bar; Ctrl+Shift+O bookmark manager; Ctrl+Shift+D bookmark all; Ctrl+Shift+A tab search; Ctrl+Shift+L, Ctrl+Shift+M, Ctrl+Shift+P basic print.
- **Ctrl+Shift+PageUp and Ctrl+Shift+PageDown:** move tab ([L249-L256](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#249)).

Chromium binds nothing to Ctrl+Y, Ctrl+Shift+S, Ctrl+], Ctrl+arrows or Ctrl+Shift+arrows on Windows or Linux. Ctrl+Left and Ctrl+Right are tab-strip keys on Android only.

**macOS.** Cmd shortcuts go through `prePerformKeyEquivalent:` before the page ([`chrome_command_dispatcher_delegate.mm` L65-L141](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/cocoa/chrome_command_dispatcher_delegate.mm#65)). That runs a command early only if `IsReservedCommandOrKey` says it is reserved ([`browser_native_widget_mac.mm` L640-L662](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/views/frame/browser_native_widget_mac.mm#640)). Other key equivalents go to the page and come back to `postPerformKeyEquivalent:` only if unhandled.

The macOS keys for the reserved commands ([`accelerators_cocoa.mm` L34-L119](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/cocoa/accelerators_cocoa.mm#34), [`global_keyboard_shortcuts_mac.mm` L111-L153](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/global_keyboard_shortcuts_mac.mm#111)):

- Cmd+T, Cmd+N, Cmd+Shift+N, Cmd+Shift+T, Cmd+W and Cmd+Q.
- Ctrl+Tab and Ctrl+Shift+Tab.
- Ctrl+PageDown and Ctrl+PageUp.
- Cmd+Shift+] and Cmd+Shift+[.
- Cmd+Option+Right and Cmd+Option+Left.

Every other Chrome binding on macOS uses Cmd, so plain Ctrl+letter is unbound in Chrome there.

**PWAs** are created as `TYPE_APP` or `TYPE_APP_POPUP` ([`web_app_launch_utils.cc` L762-L788](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/web_applications/web_app_launch_utils.cc#762)), so both checks above pass every key to the page.

**Keyboard lock** (`navigator.keyboard.lock()`, Chrome 68+ per [BCD `api/Keyboard.json`](https://github.com/mdn/browser-compat-data/blob/0ba37c4a2a69e9c6f103bb69a7802d5a058a99c5/api/Keyboard.json#L75); Firefox and Safari: no):

- **Fullscreen only:** `KeyboardLockController::LockKeyboard` unlocks unless the tab is fullscreen ([`keyboard_lock_controller.cc` L194-L210](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/exclusive_access/keyboard_lock_controller.cc#194)), and asks permission when `kKeyboardLockPrompt` is on (L128-L145).
- **Escape:** when Escape is locked, a single Esc goes to the page. Exit needs a hold of `kHoldEscapeTime = 1500 ms` (L28 and [`exclusive_access_manager.cc` L30, L193-L267](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/exclusive_access/exclusive_access_manager.cc#193)). The spec and Chrome's article say 2 seconds.
- **OS keys:** Chrome's article says keyboard lock is "only available when JavaScript-initiated full screen is active", can capture keys such as "Esc, Alt + Tab, Cmd + `, and Ctrl + N", and "can only capture keys that are granted access by the underlying operating system". As of Chrome 130 it requires permission ([developer.chrome.com](https://developer.chrome.com/docs/capabilities/web-apis/keyboard-lock)).
- **The spec:** the [Keyboard Lock spec](https://wicg.github.io/keyboard-lock/) notes that platforms keep a secure attention sequence (Ctrl+Alt+Del) and requires a long-Escape exit (§3.2, §7). It also says "requesting a key is not a guarantee that all modified versions will be made available" (§2.2.1).

**Edge** is Chromium. [Microsoft's shortcut list](https://support.microsoft.com/en-us/microsoft-edge/keyboard-shortcuts-in-microsoft-edge-50d3edab-30d9-c7e4-21ce-37fe2713cfad) adds Edge-only bindings such as Ctrl+Shift+Y (Collections), Ctrl+Shift+K (duplicate tab), Ctrl+Shift+U (Read Aloud), Ctrl+M (mute) and F9 (Immersive Reader). It lists nothing on Ctrl+Y or Ctrl+Shift+S for Windows. Whether Edge reserves any of its extra keys could not be checked.

### Firefox

Browser keys are XUL `<key>` elements in [`browser-sets.inc.xhtml`](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml). `GlobalKeyListener::IsReservedKey` treats a key as reserved only if:

- it has `reserved="true"`, or
- the site's `shortcuts` permission is set to deny.

The code is at [`GlobalKeyListener.cpp` L466-L508](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/dom/events/GlobalKeyListener.cpp#L466-L508); the permission check is `nsContentUtils::ShouldBlockReservedKeys` at [`nsContentUtils.cpp` L13241-L13272](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/dom/base/nsContentUtils.cpp#L13241-L13272). Since Firefox 48, reserved keys are not dispatched to web content at all ([bug 1203059](https://bugzilla.mozilla.org/show_bug.cgi?id=1203059)).

The `reserved="true"` keys ([L144-L149](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L144-L149), [L196-L197](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L196-L197), [L246-L254](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L246-L254), [L355-L381](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L355-L381)) are:

- **New window:** Accel+N.
- **New tab:** Accel+T.
- **Close:** Accel+W and Accel+Shift+W.
- **Private window:** Accel+Shift+P.
- **Quit:** Accel+Q on Linux and macOS; Accel+Shift+Q on Windows (`#ifdef XP_WIN`).
- **Exit fullscreen:** F11 (and Cmd+Ctrl+F on macOS). These are active only while fullscreen.

Letters come from [`browserSets.ftl`](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/locales/en-US/browser/browserSets.ftl). Accel is Ctrl on Windows and Linux and Cmd on macOS.

**Tab switching** is done separately, by system-group keydown listeners that ignore what the page does: "Don't check if the event was already consumed because tab navigation should always work". That comment is in `MozTabbox.handleEvent` ([`tabbox.js` L110-L170](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/toolkit/content/widgets/tabbox.js#L110-L170)) and `Tabbrowser.on_keydown` ([`Tabbrowser.sys.mjs` L9406-L9466](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/components/tabbrowser/Tabbrowser.sys.mjs#L9406-L9466)). Its keys, from `ShortcutUtils.getSystemActionForEvent` ([L380-L460](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/toolkit/modules/ShortcutUtils.sys.mjs#L380-L460)):

- Ctrl+Tab and Ctrl+Shift+Tab: cycle tabs.
- Ctrl+PageUp and Ctrl+PageDown: previous and next tab.
- Ctrl+Shift+PageUp and Ctrl+Shift+PageDown: move tab.
- Ctrl+F4 (not macOS): close tab.
- On macOS also Cmd+Option+arrows, Cmd+} and Cmd+{.

A [2016 note by Masayuki Nakano](https://lists.w3.org/Archives/Public/public-webapps-github/2016Jan/0255.html) (Mozilla) describes the same: Firefox "allows users to switch tab with ignoring defaultPrevented attribute".

**Non-reserved Firefox keys**, which the page can override:

- **Ctrl+letter:** Ctrl+S save, Ctrl+P print, Ctrl+F find, Ctrl+G find again, Ctrl+L location, Ctrl+K search, Ctrl+E search (Windows), Ctrl+J search (Linux) or downloads (Windows), Ctrl+H history sidebar, Ctrl+B bookmarks sidebar, Ctrl+D bookmark, Ctrl+I page info, Ctrl+O open, Ctrl+U source, Ctrl+R reload, Ctrl+Y redo (Windows, editing only).
- **Ctrl+M:** mute tab, using literal `control` on every OS ([L198](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L198)).
- **Ctrl+Shift+letter:** Ctrl+Shift+S screenshot ([L361](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L361), letter S in [`screenshots.ftl`](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/locales/en-US/browser/screenshots.ftl)), Ctrl+Shift+T restore closed tab ([L383](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L383)), Ctrl+Shift+N undo close window (L384), Ctrl+Shift+] Picture-in-Picture ([L267](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L267)).
- **Ctrl+[ and Ctrl+]:** back and forward on Linux; the same keys are Cmd+[ and Cmd+] on macOS, which also defines `XP_UNIX` ([L236-L239](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L236-L239)).
- **Ctrl+digit:** select tab, or Alt+digit on GNOME ([L390-L406](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L390-L406)).
- **F-keys:** F5 reload, F11 enter fullscreen.
- **F12:** DevTools. The key is created without `reserved` in [`DevToolsStartup.sys.mjs` L1107-L1130](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/devtools/startup/DevToolsStartup.sys.mjs#L1107-L1130).
- **Alt+letter:** menu access keys wait for content first: "If accesskey handling was forwarded to a child process, wait for the mozaccesskeynotfound event" ([`MenuBarListener.cpp` L189-L190](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/dom/xul/MenuBarListener.cpp#L189-L190)).

**Fullscreen keyboard lock** shipped in Firefox 151 (2026-05-19) as `requestFullscreen({keyboardLock: "browser"})`. It is not `navigator.keyboard.lock()`. Sources: [MDN Firefox 151 notes](https://developer.mozilla.org/en-US/docs/Mozilla/Firefox/Releases/151), [bug 2032302](https://bugzilla.mozilla.org/show_bug.cgi?id=2032302), [intent to ship](https://groups.google.com/a/mozilla.org/g/dev-platform/c/UKCVUBRrWQk), [WHATWG fullscreen PR #232](https://github.com/whatwg/fullscreen/pull/232). What it does:

- **Reserved keys:** while it is on, they "must be forwarded to content … except the fullscreen-exit shortcut (View:FullScreen)" ([`GlobalKeyListener.cpp` L456-L487](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/dom/events/GlobalKeyListener.cpp#L456-L487)).
- **Tab switching:** the tab-switching code asks content first through `KeyboardLockUtils.mustWaitForKeyboardLockRequestedReply` ([`KeyboardLockUtils.sys.mjs`](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/toolkit/modules/KeyboardLockUtils.sys.mjs)).
- **Escape:** Esc no longer exits; a long press is required.
- **Platforms:** desktop only.

Without the option, Firefox fullscreen keeps its reserved keys. [Bug 1593883](https://bugzilla.mozilla.org/show_bug.cgi?id=1593883), "Allow content to handle Accel+N and Accel+T in Full Screen mode", is still UNCONFIRMED.

### Safari / WebKit (macOS only)

- **AppKit:** sends key equivalents down the key window's view hierarchy before the menu bar ([Cocoa Event Handling Guide](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/EventOverview/EventArchitecture/EventArchitecture.html)).
- **WebKit:** `WebViewImpl::performKeyEquivalent` passes Cmd combinations through WebCore first, "This lets webpages have a crack at intercepting key-modified keypresses" ([`WebViewImpl.mm` L6782-L6814](https://github.com/WebKit/WebKit/blob/45810c5a1bc4cdeda610138a1a3bcbc66e4b852c/Source/WebKit/UIProcess/mac/WebViewImpl.mm#L6782-L6814)).
- **Safari:** Safari's own window code is closed, so which keys Safari intercepts before WebKit cannot be read. Masayuki Nakano's 2016 survey ([link](https://lists.w3.org/Archives/Public/public-webapps-github/2016Jan/0255.html)) lists Safari and Chrome on Mac reserving "Cmd+N, Cmd+W, Cmd+Q, Cmd+T, Ctrl+Tab, Ctrl+Shift+Tab", and Safari also "Cmd+R, Cmd+L, Ctrl+Home".
- **Ctrl keys:** [Apple's Safari shortcut page](https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac) lists only Ctrl+Tab and Ctrl+Shift+Tab (plus Ctrl+Cmd+1 and Ctrl+Cmd+2) as Ctrl shortcuts, and "Exit full-screen view | Esc".
- **Keyboard lock:** WebKit has a `keyboardLock` member (`none`, `browser`, `system`) in [`FullscreenOptions.idl` L36-L46](https://github.com/WebKit/WebKit/blob/45810c5a1bc4cdeda610138a1a3bcbc66e4b852c/Source/WebCore/dom/FullscreenOptions.idl#L36-L46). It sits behind `FullScreenKeyboardLock`, `status: unstable, defaultValue: false` ([`UnifiedWebPreferences.yaml` L2702-L2709](https://github.com/WebKit/WebKit/blob/45810c5a1bc4cdeda610138a1a3bcbc66e4b852c/Source/WTF/Scripts/Preferences/UnifiedWebPreferences.yaml#L2702-L2709)), and "unstable" means "OFF by default". BCD nevertheless lists Safari 26.4 ([`api/Element.json` L9633](https://github.com/mdn/browser-compat-data/blob/0ba37c4a2a69e9c6f103bb69a7802d5a058a99c5/api/Element.json#L9633)). A WHATWG reviewer found "it doesn't do anything in WebKit" ([thread](https://lists.w3.org/Archives/Public/public-webapps-github/2026Apr/0278.html)). Treat Safari as having no keyboard lock.
- **Other platforms:** Safari does not exist on Windows or Linux.

### Operating systems

These never reach any browser in contexts (a) or (b), and reach a Chromium page in (c) only where the OS lets keyboard lock grab them:

- **Windows:** Ctrl+Alt+Del (the secure attention sequence, [Keyboard Lock spec §3.2](https://wicg.github.io/keyboard-lock/)), the Win key, Alt+Tab.
- **macOS:** Cmd+Tab, Cmd+Space, Ctrl+Space (input source), Cmd+` and Ctrl+Cmd+F ([Apple Mac keyboard shortcuts](https://support.apple.com/en-us/102650)); Mission Control's Ctrl+arrows. Apple's page also says the top-row keys act as F1–F12 only "combine[d] with the Fn (Function) or Globe key".
- **Linux:** whatever the desktop or compositor binds.

**AltGr is Ctrl+Alt on Windows.** Chromium refuses Ctrl+Alt accelerators for that reason ([`accelerator_table.cc` L42-L43](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#42), and the DCHECK at L414-L420, "Accelerators with Ctrl+Alt are reserved by Windows."), and Firefox's menu code notes "CTRL+ALT == AltGR" ([`MenuBarListener.cpp` L344-L346](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/dom/xul/MenuBarListener.cpp#L344-L346)).

### Terminal emulators in the browser

- **xterm.js** encodes Ctrl+] from `keyCode === 221` and Ctrl+letter from `keyCode` 65–90 ([`Keyboard.ts` L312-L332](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/common/input/Keyboard.ts#L312-L332)). keyCode 221 is `VK_OEM_6`, which Microsoft describes as varying by keyboard and being "']}'" only on the US layout ([Virtual-Key Codes](https://learn.microsoft.com/en-us/windows/win32/inputdev/virtual-key-codes)). On layouts where `]` needs AltGr, Ctrl+] is hard or impossible to type, exactly as in a native terminal.
- **Option on macOS:** Option+letter is a third-level shift on macOS unless `macOptionIsMeta` is set (L333-L334).
- **Ctrl+N:** asked about intercepting Ctrl+N, the xterm.js maintainer answered "I don't think the browser lets you intercept keystrokes like that" ([xterm.js #2812](https://github.com/xtermjs/xterm.js/issues/2812)).
- **IMEs:** under a CJK IME, Ctrl+letter arrives as keyCode 229 and is dropped ([#6065](https://github.com/xtermjs/xterm.js/issues/6065)).
- **VS Code for the web** classifies keyboard support as `Always` for native or standalone (installed) windows, `FullScreen` where `navigator.keyboard` exists or the browser is Safari, else `None` ([`canIUse.ts` L31-L41](https://github.com/microsoft/vscode/blob/9f04a0193e2883b3cb6e8091b6eeb7ee9d519c5b/src/vs/base/browser/canIUse.ts#L31-L41)). On entering fullscreen it calls `navigator.keyboard.lock(['Escape'])` ([`keybindingService.ts` L244-L262](https://github.com/microsoft/vscode/blob/9f04a0193e2883b3cb6e8091b6eeb7ee9d519c5b/src/vs/workbench/services/keybinding/browser/keybindingService.ts#L244-L262)). Outside fullscreen in a tab, it drops any default binding on Ctrl/Cmd+digit or Ctrl/Cmd+Alt+Left/Right (`_assertBrowserConflicts`, [L505-L560](https://github.com/microsoft/vscode/blob/9f04a0193e2883b3cb6e8091b6eeb7ee9d519c5b/src/vs/workbench/services/keybinding/browser/keybindingService.ts#L505-L560)).

## Per-key table

Legend:

- **yes:** the page gets the keydown and `preventDefault()` stops the browser.
- **no:** the browser acts and the page cannot stop it (or never sees the key).
- **OS:** the OS takes it before the browser.

Columns are (a) tab, (b) PWA, (c) fullscreen with keyboard lock. Chromium covers Chrome and Edge; "Win/Lin" means Windows and Linux.

For (c), Chromium means `navigator.keyboard.lock()` in Fullscreen-API fullscreen, and Firefox means `keyboardLock: "browser"` (151+). Safari has no working lock, so its (c) is plain fullscreen. Chromium's (c) is also what plain fullscreen gives, apart from Escape and OS keys. Firefox (b) and Safari (b) are unverified; see below.

| Key | Chromium (a) | Chromium (b) | Chromium (c) | Firefox (a) | Firefox (c) | Safari macOS (a) | Notes |
|---|---|---|---|---|---|---|---|
| **Ctrl+]** | yes | yes | yes | yes | yes | yes | Firefox Linux: forward if not prevented. Layout-dependent (`VK_OEM_6`). |
| **Ctrl+S** | yes | yes | yes | yes | yes | yes | Save page. Also XOFF in terminals with IXON. |
| **Ctrl+Shift+S** | yes | yes | yes | yes | yes | yes | Firefox screenshot. Same byte as Ctrl+S in legacy terminals. |
| **Ctrl+Y** | yes | yes | yes | yes | yes | yes | Unbound in Chromium. Firefox: redo on Windows, editing only. |
| **Ctrl+T** | **no** | yes | yes | **no** | yes | yes | Reserved new tab. macOS uses Cmd+T, so Ctrl+T is free there. |
| **Ctrl+R** | yes | yes | yes | yes | yes | yes | Reload. |
| **Ctrl+PageUp/PageDown** | **no** | yes | yes | **no** | yes | unverified | Reserved previous/next tab, macOS included. |
| **Ctrl+Tab, Ctrl+Shift+Tab** | **no** | yes | yes | **no** | yes | **no** (Apple, survey) | Cycle tabs, macOS included. |
| **Ctrl+W** | **no** | yes | yes | **no** | yes | yes (Cmd+W is Safari's) | Close tab. macOS Chrome and Firefox use Cmd+W, so Ctrl+W is free there. |
| **Ctrl+N** | **no** | yes | yes | **no** | yes | yes | New window (Cmd on macOS). |
| **Ctrl+Shift+N** | **no** | yes | yes | yes | yes | yes | Chromium incognito; Firefox undo close window. |
| **Ctrl+Shift+T** | **no** | yes | yes | yes | yes | yes | Chromium restore tab is reserved; Firefox's is not. |
| **Ctrl+L, Ctrl+K, Ctrl+P, Ctrl+F** | yes | yes | yes | yes | yes | yes | Location, search, print, find. Firefox reserves Ctrl+Shift+P (private window). |
| **Ctrl+H, Ctrl+J, Ctrl+D** | yes | yes | yes | yes | yes | yes | History, downloads/search, bookmark. Legacy BS, LF, EOF. |
| **Ctrl+Q** | yes | yes | yes | **no** on Linux; yes on Windows and macOS | yes | yes | Firefox quit is Ctrl+Q on Linux, Ctrl+Shift+Q (reserved) on Windows. Also XON. |
| **Ctrl+arrows** | yes; **OS** on macOS | same | yes; macOS unverified | yes; **OS** on macOS | same | **OS** | Mission Control and Spaces on macOS. |
| **Ctrl+Shift+arrows** | yes | yes | yes | yes | yes | yes | Firefox moves tabs only when the tab strip has focus. macOS defaults unverified. |
| **Alt+letter** | yes (Win/Lin) | yes | yes | yes (Win/Lin) | yes | Option types characters | Browsers bind Alt+D, E, F and menu access keys. On macOS Option is a character modifier. |
| **Alt+digit** | yes | yes | yes | yes | yes | Option types characters | Select tab on Linux and GNOME. |
| **Ctrl+digit** | yes | yes | yes | yes | yes | yes | Select tab (Cmd on macOS). Unusable in legacy terminals. VS Code web avoids it. |
| **F1–F12** | yes | yes | yes, except F11 | yes; exit-fullscreen F11 **no** | F11 **no** | top row needs Fn | F5 reload, F11 fullscreen, F12 DevTools, all preventable in a tab. |
| **Escape in fullscreen** | exits; page cannot stop | exits | yes; hold 1.5 s exits | exits | yes; long press exits | exits | Without lock, Esc ends Fullscreen-API fullscreen in every browser. |
| **Escape in a tab** | yes | yes | — | yes | — | yes | Stop or close find bar if not prevented. |
| **Alt+F4, Ctrl+F4** | **no** | yes, then **OS** | yes | Ctrl+F4 **no** | yes | n/a | Chromium close window and tab. Alt+F4 is also Windows' own. |
| **Cmd+anything (macOS)** | Cmd+T/N/W/Q, Shift+N/T, Shift+]/[, Opt+arrows **no**; rest yes | yes | yes, except Cmd+Q and Ctrl+Cmd+F | Cmd+N/T/W/Q, Shift+P, Shift+W **no** | yes, except Ctrl+Cmd+F | Cmd+N/T/W/Q **no** (survey), Cmd+R/L likely **no** | Terminals do not transmit Cmd, so it is out of scope for shared bindings. Cmd+Tab, Cmd+Space and Cmd+` are **OS**. |

Two more cases:

- **Any preventable key fails without page focus.** If focus is in the address bar, DevTools or a browser dialog, the page never sees it and the browser acts.
- **Linux text-editing keys:** on Linux, Chromium unreserves any key the user has bound as a GTK text-editing key ([`browser_command_controller.cc` L417-L427](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/browser_command_controller.cc#417)). This only adds keys to the page's set.

## Proposed safe set

These are the keys that meet both conditions:

- distinct in legacy terminal encoding: Ctrl+letter, excluding C, D, Z, \, H, I, J, M and [;
- receivable and preventable in an ordinary tab of Chrome/Edge, Firefox and Safari on Windows, Linux and macOS.

**Ctrl+A, Ctrl+B, Ctrl+E, Ctrl+F, Ctrl+G, Ctrl+K, Ctrl+L, Ctrl+O, Ctrl+P, Ctrl+R, Ctrl+S, Ctrl+U, Ctrl+V, Ctrl+X, Ctrl+Y**, plus the non-letter controls **Ctrl+]**, **Ctrl+^** (Ctrl+6) and **Ctrl+_** (Ctrl+-, Ctrl+/).

Excluded on browser grounds:

- **Ctrl+T, Ctrl+N, Ctrl+W:** reserved in Chromium and Firefox on Windows and Linux. The page never gets them.
- **Ctrl+Q:** reserved quit in Firefox on Linux.
- **Ctrl+PageUp, Ctrl+PageDown, Ctrl+Tab:** not letters, and reserved anyway. They work only in a Chromium PWA or in fullscreen.

Caveats on the safe set:

- **Clipboard keys.** Ctrl+V, Ctrl+X and Ctrl+A are paste, cut and select-all on Windows and Linux. A page that `preventDefault()`s Ctrl+V gets no `paste` event, and xterm.js relies on that event for clipboard paste. Keep these out of defaults.
- **Ctrl+P.** Ctrl+Shift+P is reserved in Firefox (private window). A user who adds Shift by habit gets a private window, not the command.
- **Ctrl+^ and Ctrl+_.** In browsers these are Ctrl+6 and Ctrl+- (select tab 6, zoom out). Both are preventable. On non-US layouts the physical keys differ.
- **Ctrl+].** It is preventable everywhere, but Firefox on Linux binds it to Forward. If the page lacks focus, the user navigates away.
- **Ctrl+F, Ctrl+L, Ctrl+R, Ctrl+S, Ctrl+P.** These shadow well-known browser commands. Users lose Find, Reload and the rest while the monitor has focus. That is the trade-off every web terminal makes.
- **Ctrl+S and Ctrl+Q** are also XOFF and XON, a terminal-side concern covered by the terminals note.

**Against the monitor's current defaults** (`docs/tui/keyboard.md` on `feature/monitor-ui-redo`):

- **Ctrl+S, Ctrl+Shift+S, Ctrl+Y, Ctrl+R and Ctrl+]:** fine.
- **Ctrl+T** (take control): never reaches a page in an ordinary Chrome, Edge or Firefox tab on Windows or Linux.
- **Ctrl+PageUp and Ctrl+PageDown** (previous and next session): never reach a page in an ordinary tab in any of the three browsers.

These three need browser fallbacks (prefix bindings already exist for the palette), or different defaults, if the defaults must behave identically in a tab.

## Unverified

- **Safari's reserved keys.** Safari's window code is closed. The Cmd+N/W/Q/T, Ctrl+Tab and Cmd+R/L list rests on a 2016 survey and Apple's shortcut list, not on source. Whether Safari reserves Ctrl+PageUp or Ctrl+PageDown, and whether the survey's "Ctrl+Home" is still reserved, is unknown.
- **Safari keyboard lock.** BCD says Safari 26.4 ships `keyboardLock`; WebKit main has it `unstable`, off by default. Whether Safari 26.4 enables it by its own setting was not established.
- **Safari web apps** (macOS "Add to Dock") and **Firefox web apps** (Windows taskbar tabs): whether they reserve fewer keys than a tab was not found in any source. The table's (b) column is Chromium only.
- **Edge-specific keys.** Edge's added shortcuts (Ctrl+Shift+Y, Ctrl+Shift+K, Ctrl+Shift+U, Ctrl+M, F9) are assumed non-reserved because Edge is Chromium; Edge's source was not read. Microsoft's page does not list Ctrl+Shift+S for Windows, though Edge's Web capture is commonly on that key.
- **Chrome quit on Linux.** Chrome's accelerator table has no Ctrl+Shift+Q, though Chrome's Linux menu is commonly said to show it. Where that binding lives, and whether it is reserved through `IDC_EXIT`, was not traced.
- **Keyboard lock on macOS.** Which OS keys Chromium can capture there (Cmd+Tab, Mission Control's Ctrl+arrows) was not read in source. Chrome's article names Cmd+` as capturable.
- **Escape hold time.** Chromium's code uses 1.5 s; the spec and Chrome's article say 2 s.
- **Ctrl+] on non-US layouts.** The claim that it is hard to type there (for example German, where `]` is AltGr+9) is reasoned from `VK_OEM_6` and xterm.js's keyCode test, not tested.
- **Ctrl+Shift+arrows on macOS** was not checked against macOS defaults.
- **Live behaviour.** No claim here was confirmed by pressing keys in a real browser.
