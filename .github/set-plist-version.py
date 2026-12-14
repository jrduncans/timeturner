"""Set the top-level version of an Alfred workflow's info.plist.

Usage: set-plist-version.py <info.plist> <version>

The release workflow packages on Linux, which has no PlistBuddy.
"""

import plistlib
import sys

path, version = sys.argv[1], sys.argv[2]
with open(path, "rb") as f:
    plist = plistlib.load(f)
plist["version"] = version
with open(path, "wb") as f:
    plistlib.dump(plist, f, sort_keys=False)
