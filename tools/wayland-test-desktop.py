"""Minimal StatusNotifier host and a separate native Wayland window for the integration test."""

import sys
from pathlib import Path

mode, output = sys.argv[1:]
path = Path(output)
if mode == "focus":
    import gi

    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk

    def record_focus(state):
        path.write_text(state + "\n")
        return False

    window = Gtk.Window(title="Independent Wayland focus test")
    window.set_default_size(360, 170)
    window.add(Gtk.Entry())
    window.connect("focus-in-event", lambda *_: record_focus("in"))
    window.connect("focus-out-event", lambda *_: record_focus("out"))
    window.show_all()
    window.present()
    Gtk.main()
else:
    import dbus
    import dbus.service
    from dbus.mainloop.glib import DBusGMainLoop
    from gi.repository import GLib

    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    interface = "org.kde.StatusNotifierWatcher"
    name = dbus.service.BusName(interface, bus=bus)

    class Watcher(dbus.service.Object):
        @dbus.service.method(interface, in_signature="s")
        def RegisterStatusNotifierItem(self, item):
            path.write_text(item)

        @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
        def Get(self, interface, prop):
            if prop == "IsStatusNotifierHostRegistered":
                return dbus.Boolean(True)
            return dbus.Int32(0)

    watcher = Watcher(name, "/StatusNotifierWatcher")
    path.with_suffix(".ready").touch()
    GLib.MainLoop().run()
