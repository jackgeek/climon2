#!/usr/bin/env python3
"""PROTOTYPE, throw away. Not monitor code. Never merged.

The shared terminal prototype for the map "Chart the TUI improvements drawn
from the web view prototype" (#1284): the whole redesigned TUI in variant E's
look, with made-up sessions and relays. See look1284/README.md.

Run:  python3 crates/climon2-monitor-tui/prototypes/tui_look_1284.py
Then: F12 (or Ctrl+\\) opens the prototype menu; Ctrl+P the command palette.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from look1284.main import main  # noqa: E402

if __name__ == "__main__":
    main()
