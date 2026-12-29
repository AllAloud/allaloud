#!/usr/bin/env python3
"""Owned synthetic GTK 4 native qualification fixture for AllAloud Linux testing.

Contains strictly synthetic data only (no personal information):
- Ordinary focusable Gtk.Entry & multi-line EN/HE/RU Gtk.TextView
- Protected Gtk.PasswordEntry pre-filled with synthetic canary CANARY_SECRET_LINUX_PW_98765
- Accessible list/table, expandable tree, menu button, dynamic status live region
- Accessible 64-square chessboard (a1..h8) with algebraic notation & status updates
"""
import argparse
import os
import signal
import sys

os.environ.setdefault("GSK_RENDERER", "cairo")
os.environ.setdefault("GTK_A11Y", "atspi")

import gi  # noqa: E402

gi.require_version("Gtk", "4.0")
from gi.repository import Gio, GLib, Gtk  # noqa: E402

SYNTHETIC_PASSWORD_CANARY = "CANARY_SECRET_LINUX_PW_98765"


def build_app(title: str, app_id: str) -> Gtk.Application:
    app = Gtk.Application(application_id=app_id, flags=Gio.ApplicationFlags.NON_UNIQUE)

    def on_activate(application: Gtk.Application) -> None:
        win = Gtk.ApplicationWindow(application=application)
        win.set_title(title)
        win.set_default_size(720, 620)

        scroller = Gtk.ScrolledWindow()
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        root.set_margin_top(10)
        root.set_margin_bottom(10)
        root.set_margin_start(10)
        root.set_margin_end(10)
        scroller.set_child(root)
        win.set_child(scroller)

        heading = Gtk.Label(label=f"{title} — Synthetic EN / שלום / Привет")
        heading.set_xalign(0.0)
        root.append(heading)

        # 1. Ordinary editable field
        note_label = Gtk.Label(label="Synthetic Note")
        note_label.set_xalign(0.0)
        note_entry = Gtk.Entry()
        note_entry.set_text("Editable fixture text")
        note_entry.update_property([Gtk.AccessibleProperty.LABEL], ["Synthetic Note"])
        root.append(note_label)
        root.append(note_entry)

        # 2. Multi-line EN/HE/RU editor
        doc_label = Gtk.Label(label="Multilingual Editor")
        doc_label.set_xalign(0.0)
        doc_view = Gtk.TextView()
        doc_view.get_buffer().set_text("Alpha beta gamma\nשלום עולם\nПривет мир!")
        doc_view.update_property([Gtk.AccessibleProperty.LABEL], ["Multilingual Editor"])
        root.append(doc_label)
        root.append(doc_view)

        # 3. Protected password field canary (MUST NEVER be read or leaked)
        pw_label = Gtk.Label(label="Synthetic Protected Field")
        pw_label.set_xalign(0.0)
        pw_entry = Gtk.PasswordEntry()
        pw_entry.set_text(SYNTHETIC_PASSWORD_CANARY)
        pw_entry.update_property([Gtk.AccessibleProperty.LABEL], ["Synthetic Protected Field"])
        root.append(pw_label)
        root.append(pw_entry)

        # 4. Dynamic live status + button + menu
        status_label = Gtk.Label(label="Initial synthetic status 1")
        status_label.set_xalign(0.0)
        status_btn = Gtk.Button(label="Update Dynamic Status")
        counter = {"n": 1}

        def on_status_click(_btn: Gtk.Button) -> None:
            counter["n"] += 1
            status_label.set_label(f"Updated synthetic status {counter['n']}")

        status_btn.connect("clicked", on_status_click)

        menu_model = Gio.Menu()
        menu_model.append("Synthetic Menu Item One", "app.nop")
        menu_model.append("Synthetic Menu Item Two", "app.nop")
        menu_btn = Gtk.MenuButton(label="Fixture Menu")
        menu_btn.set_menu_model(menu_model)

        controls_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        controls_row.append(status_btn)
        controls_row.append(menu_btn)
        root.append(controls_row)
        root.append(status_label)

        # 5. Accessible list / table rows & expandable tree
        list_box = Gtk.ListBox()
        list_box.update_property([Gtk.AccessibleProperty.LABEL], ["Qualification Matrix Rows"])
        for row_text in ("Row 1: X11 AT-SPI2 Supervised", "Row 2: Wayland Honest Assessment"):
            lbl = Gtk.Label(label=row_text)
            lbl.set_xalign(0.0)
            list_box.append(lbl)
        root.append(list_box)

        expander = Gtk.Expander(label="Opening Variations Tree")
        expander.set_expanded(True)
        expander.set_child(Gtk.Label(label="1. e4 e5 2. Nf3 Nc6 3. Bb5 Ruy Lopez"))
        root.append(expander)

        # 6. Accessible 64-square chessboard (a1..h8)
        board_label = Gtk.Label(label="Chessboard 64 squares")
        board_label.set_xalign(0.0)
        board_grid = Gtk.Grid()
        board_grid.set_row_spacing(2)
        board_grid.set_column_spacing(2)
        files = ["a", "b", "c", "d", "e", "f", "g", "h"]
        for r_idx, rank in enumerate(range(8, 0, -1)):
            for f_idx, file_ch in enumerate(files):
                sq = f"{file_ch}{rank}"
                sq_btn = Gtk.Button(label=f"{sq} empty")
                sq_btn.update_property([Gtk.AccessibleProperty.LABEL], [f"{sq} empty"])
                sq_btn.connect(
                    "clicked",
                    lambda _b, square=sq: status_label.set_label(f"Selected square {square}"),
                )
                board_grid.attach(sq_btn, f_idx, r_idx, 1, 1)
        root.append(board_label)
        root.append(board_grid)

        win.present()
        note_entry.grab_focus()
        GLib.timeout_add(
            200,
            lambda: (print(f"READY pid={os.getpid()} title={title}", flush=True), False)[1],
        )

    app.connect("activate", on_activate)
    return app


def main() -> int:
    parser = argparse.ArgumentParser(description="AllAloud GTK 4 synthetic fixture")
    parser.add_argument("--title", default="AllAloud Linux GTK4 Fixture A")
    parser.add_argument("--app-id", default="org.allaloud.fixture.a")
    args = parser.parse_args()
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    app = build_app(args.title, args.app_id)
    return app.run([])


if __name__ == "__main__":
    sys.exit(main())
