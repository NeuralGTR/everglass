"""Stands in for the part of a Linux desktop that shares its settings, shows notifications and knows where it is.

USR1 asks for less motion. With the word `no` its user doesn't want to say where they are, and its
notifications read no markup.
"""

import signal
import sys
import xml.etree.ElementTree as xml

import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

NAME = "org.freedesktop.portal.Settings"
WHERE, KEY = "org.freedesktop.appearance", "reduced-motion"
SHOWS = "org.freedesktop.Notifications"
PLACE = "org.freedesktop.portal.Location"
ROOT = "/org/freedesktop/portal/desktop"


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

    @dbus.service.method(PLACE, in_signature="a{sv}", out_signature="o", sender_keyword="who")
    def CreateSession(self, how, who):
        assert how["accuracy"] == 3
        name = str(how["session_handle_token"])
        self.session = Session(bus, f"{ROOT}/session/{who[1:].replace('.', '_')}/{name}")
        return self.session.path

    @dbus.service.method(PLACE, in_signature="osa{sv}", out_signature="o", sender_keyword="who")
    def Start(self, session, window, how, who):
        assert session == self.session.path
        request = Request(bus, f"{ROOT}/request/{who[1:].replace('.', '_')}/{how['handle_token']}")
        # The user thinks about it for a moment.
        GLib.timeout_add(300, self.answer, request, session)
        return request.path

    def answer(self, request, session):
        no = "no" in sys.argv
        request.Response(dbus.UInt32(no), dbus.Dictionary({}, signature="sv"))
        if not no:
            # Someone else's comes first.
            self.LocationUpdated(dbus.ObjectPath(ROOT + "/session/other"), {"Latitude": 1.0, "Longitude": 1.0})
            self.LocationUpdated(dbus.ObjectPath(session), {"Latitude": 52.52, "Longitude": -13.4})
        return False

    @dbus.service.signal(PLACE, signature="oa{sv}")
    def LocationUpdated(self, session, place):
        pass


class Request(dbus.service.Object):
    def __init__(self, bus, path):
        super().__init__(bus, path)
        self.path = dbus.ObjectPath(path)

    @dbus.service.signal("org.freedesktop.portal.Request", signature="ua{sv}")
    def Response(self, code, facts):
        pass


class Session(dbus.service.Object):
    def __init__(self, bus, path):
        super().__init__(bus, path)
        self.path = dbus.ObjectPath(path)

    @dbus.service.method("org.freedesktop.portal.Session")
    def Close(self):
        self.remove_from_connection()


class Notices(dbus.service.Object):
    """Its user presses what says so, once it is shown as it was written."""

    last = 0

    @dbus.service.method(SHOWS, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, replaces, icon, title, body, actions, hints, timeout):
        self.last += 1
        if self.reads_markup():
            read = xml.fromstring(f"<body>{body}</body>")
            assert len(read) == 0, "it has markup"
            body = read.text
        if (title, body) == ("The <second> & last", "Press <b>here</b> & now &lt;") and "default" in actions:
            GLib.timeout_add(300, self.ActionInvoked, dbus.UInt32(self.last), "default")
        return self.last

    @dbus.service.method(SHOWS, out_signature="as")
    def GetCapabilities(self):
        return ["body", "actions"] + ["body-markup"] * self.reads_markup()

    def reads_markup(self):
        return "no" not in sys.argv

    @dbus.service.method(SHOWS, out_signature="ssss")
    def GetServerInformation(self):
        return "desktop", "everglass", "1", "1.2"

    @dbus.service.signal(SHOWS, signature="us")
    def ActionInvoked(self, number, action):
        pass


dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = dbus.service.BusName("org.freedesktop.portal.Desktop", bus)
shows = dbus.service.BusName(SHOWS, bus)
settings = Settings(bus, ROOT)
notices = Notices(bus, "/org/freedesktop/Notifications")
GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR1, settings.change)
GLib.MainLoop().run()
