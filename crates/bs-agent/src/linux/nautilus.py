# The entry "BulkShare" in GNOME Files. Made by BulkShare, which also removes it again.
import os
import subprocess

from gi.repository import GObject, Nautilus

PROGRAM = "PROGRAM"


class BulkShare(GObject.GObject, Nautilus.MenuProvider):
    # Older versions also hand over the window.
    def get_file_items(self, *arguments):
        paths = [file.get_location().get_path() for file in arguments[-1]]
        # Files that are not on this computer have no path.
        if not paths or None in paths or not os.path.exists(PROGRAM):
            return []
        item = Nautilus.MenuItem(
            name="BulkShare::send", label="BulkShare", tip="Send with BulkShare", icon="bulkshare"
        )
        item.connect("activate", self.send, paths)
        return [item]

    def send(self, _item, paths):
        # Not as arguments, because there is a limit for them.
        program = subprocess.Popen([PROGRAM, "--send", "-"], stdin=subprocess.PIPE, start_new_session=True)
        with program.stdin as names:
            names.write(b"\0".join(os.fsencode(path) for path in paths))
