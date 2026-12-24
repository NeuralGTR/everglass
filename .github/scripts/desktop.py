"""Stands in for the part of a Linux desktop that shares its settings. USR1 asks for less motion."""

import signal

import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

NAME = "org.freedesktop.portal.Settings"
WHERE, KEY = "org.freedesktop.appearance", "reduced-motion"


class Settings(dbus.service.Object):
    still = 0

    @dbus.service.method(NAME, in_signature="ss", out_signature="v")
    def Read(self, where, key):
        if (where, key) != (WHERE, KEY):
            raise dbus.DBusException("no such setting", name="org.freedesktop.portal.Error.NotFound")
        # The old way to ask gets its answer wrapped twice.
        return dbus.UInt32(self.still, variant_level=2)

    @dbus.service.signal(NAME, signature="ssv")
    def SettingChanged(self, where, key, value):
        pass

    def change(self):
        self.still = 1
        self.SettingChanged(WHERE, KEY, dbus.UInt32(1, variant_level=1))
        return True


dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = dbus.service.BusName("org.freedesktop.portal.Desktop", bus)
settings = Settings(bus, "/org/freedesktop/portal/desktop")
GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR1, settings.change)
GLib.MainLoop().run()
