"""Build two installable prototype workflows in target/prototype.

- timeturner-prototype: the real workflow, with its own bundle ID and with keywords (ttp, and
  ttpm for the alternate) that don't clash with an installed copy.
- my-timeturner: an example of a workflow a user would own, whose keyword (ttpx) calls the
  timeturner CLI with their options. It uses this checkout's binary.

Run `cargo build --release` first.
"""

import copy
import pathlib
import plistlib
import zipfile

root = pathlib.Path(__file__).resolve().parent.parent
binary = root / "target/release/timeturner"
out = root / "target/prototype"
out.mkdir(parents=True, exist_ok=True)
source = plistlib.loads((root / "alfred/info.plist").read_bytes())


def package(name, plist, *files):
    with zipfile.ZipFile(out / f"{name}.alfredworkflow", "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("info.plist", plistlib.dumps(plist, sort_keys=False))
        for file in files:
            z.write(file, file.name)


proto = copy.deepcopy(source)
proto |= {"bundleid": "timeturner-prototype", "name": "Timeturner Prototype", "version": "3.0.0"}
keywords = {"timeturner": "timeturnerprototype", "tt": "ttp"}
for obj in proto["objects"]:
    keyword = obj["config"].get("keyword")
    if keyword in keywords:
        obj["config"]["keyword"] = keywords[keyword]
for field in proto["userconfigurationconfig"]:
    if field["variable"] == "alt_keyword":
        field["config"]["default"] = "ttpm"
package("timeturner-prototype", proto, binary, root / "alfred/icon.png")

mine = copy.deepcopy(source)
mine |= {"bundleid": "my-timeturner", "name": "My Timeturner", "version": "1.0.0"}
mine["readme"] = "Example of a personal keyword that calls the timeturner CLI"
mine["userconfigurationconfig"] = []
script = next(o for o in mine["objects"] if o["config"].get("keyword") == "tt")
script["config"]["keyword"] = "ttpx"
script["config"]["script"] = f'"{binary}" --alfred -u millis -- "$1"\n'
keep = {script["uid"], *(c["destinationuid"] for c in mine["connections"][script["uid"]])}
mine["objects"] = [o for o in mine["objects"] if o["uid"] in keep]
mine["connections"] = {u: c for u, c in mine["connections"].items() if u in keep}
mine["uidata"] = {u: c for u, c in mine["uidata"].items() if u in keep}
package("my-timeturner", mine, root / "alfred/icon.png")
print(f"Wrote {out}")
