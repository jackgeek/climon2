"""PROTOTYPE: bytes from the host to key, mouse and paste events."""

CSI_TILDE = {"1": "home", "2": "insert", "3": "delete", "4": "end", "5": "pgup", "6": "pgdn",
             "7": "home", "8": "end", "15": "f5", "17": "f6", "18": "f7", "19": "f8",
             "20": "f9", "21": "f10", "23": "f11", "24": "f12"}
CSI_FINAL = {"A": "up", "B": "down", "C": "right", "D": "left", "H": "home", "F": "end",
             "P": "f1", "Q": "f2", "R": "f3", "S": "f4", "Z": "btab"}
MODS = {"2": "shift+", "3": "alt+", "4": "alt+shift+", "5": "ctrl+", "6": "ctrl+shift+", "7": "ctrl+alt+"}


def ctrl_name(b):
    if b == 0x09:
        return "tab"
    if b in (0x0d, 0x0a):
        return "enter"
    if b in (0x7f, 0x08):
        return "backspace"
    if b == 0x1b:
        return "esc"
    if b == 0:
        return "ctrl+@"
    if 1 <= b <= 26:
        return "ctrl+" + chr(b + 96)
    return {0x1c: "ctrl+\\", 0x1d: "ctrl+]", 0x1e: "ctrl+^", 0x1f: "ctrl+_"}.get(b, "ctrl+?")


def parse(data):
    """Return a list of events: ("key", name), ("mouse", b, x, y, pressed), ("paste", text)."""
    s = data.decode("utf-8", "replace")
    out = []
    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c == "\x1b":
            if s.startswith("\x1b[200~", i):
                end = s.find("\x1b[201~", i)
                end = n if end < 0 else end
                out.append(("paste", s[i + 6:end]))
                i = end + 6
                continue
            if i + 1 >= n:
                out.append(("key", "esc"))
                i += 1
                continue
            nx = s[i + 1]
            if nx == "[" or nx == "O":
                j = i + 2
                if nx == "[" and j < n and s[j] == "<":  # SGR mouse
                    k = j + 1
                    while k < n and s[k] not in "Mm":
                        k += 1
                    try:
                        b, x, y = (int(v) for v in s[j + 1:k].split(";"))
                        out.append(("mouse", b, x - 1, y - 1, s[k] == "M"))
                    except (ValueError, IndexError):
                        pass
                    i = k + 1
                    continue
                k = j
                while k < n and (s[k].isdigit() or s[k] == ";"):
                    k += 1
                if k >= n:
                    i = n
                    continue
                params, final = s[j:k], s[k]
                parts = params.split(";")
                mod = MODS.get(parts[1], "") if len(parts) > 1 else ""
                if final == "~":
                    name = CSI_TILDE.get(parts[0], "")
                else:
                    name = CSI_FINAL.get(final, "")
                if name:
                    out.append(("key", mod + name))
                i = k + 1
                continue
            if nx == "\x1b" and i + 2 < n and s[i + 2] == "[":  # ESC ESC [ A: Alt+arrow
                sub = parse(s[i + 1:i + 4].encode())
                if sub and sub[0][0] == "key":
                    out.append(("key", "alt+" + sub[0][1]))
                    i += 4
                    continue
            # Alt + key
            ch = nx
            name = ctrl_name(ord(ch)) if ord(ch) < 32 or ord(ch) == 0x7f else ch
            out.append(("key", "alt+" + name))
            i += 2
            continue
        b = ord(c)
        if b < 32 or b == 0x7f:
            out.append(("key", ctrl_name(b)))
        else:
            out.append(("key", c))
        i += 1
    return out


def show(name, prefix="ctrl+]"):
    """A key as the monitor shows it: Ctrl+], Ctrl+^, Ctrl+_ as Ctrl+5, 6, 7."""
    if name == "ctrl+]":
        return "Ctrl+5"
    if name == "ctrl+^":
        return "Ctrl+6"
    if name == "ctrl+_":
        return "Ctrl+7"
    words = {"up": "Up", "down": "Down", "left": "Left", "right": "Right", "home": "Home", "end": "End",
             "pgup": "PageUp", "pgdn": "PageDown", "delete": "Delete", "enter": "Enter", "tab": "Tab",
             "esc": "Escape", "backspace": "Backspace", "btab": "Shift+Tab"}
    parts = name.split("+")
    if name.endswith("++"):
        parts = parts[:-2] + ["+"]
    key = parts[-1]
    mods = [p.capitalize() for p in parts[:-1]]
    key = words.get(key, key.upper() if len(key) == 1 and key.isalpha() else key)
    if key.startswith("f") and key[1:].isdigit():
        key = key.upper()
    return "+".join(mods + [key])
