#!/usr/bin/env python3
"""Owned local WebKitGTK browser fixture (no network, no private profile)."""
import pathlib
import sys
import gi
gi.require_version("Gtk", "3.0")
gi.require_version("WebKit2", "4.1")
from gi.repository import Gtk, WebKit2

window = Gtk.Window(title="AllAloud isolated WebKitGTK fixture")
window.set_default_size(900, 700)
view = WebKit2.WebView.new_with_context(WebKit2.WebContext.new_ephemeral())
view.get_settings().set_enable_javascript(True)
window.add(view)
window.connect("destroy", Gtk.main_quit)
view.connect("load-changed", lambda _, event: print("READY", flush=True)
             if event == WebKit2.LoadEvent.FINISHED else None)
view.load_uri(pathlib.Path(sys.argv[1]).resolve().as_uri())
window.show_all()
view.grab_focus()
Gtk.main()
