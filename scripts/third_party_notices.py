"""Writes THIRD-PARTY-NOTICES.txt: the licenses of the code inside Fermata.exe.

The release ZIP carries it beside the exe. It holds Fermata's own license, the
license of Microsoft's WebView2 loader (statically linked by webview2-com-sys), and
the license of every Rust crate compiled into the exe: normal dependencies for the
Windows target, without procedural macros and build scripts, which only run while
building. Identical license texts are written once, with the crates they cover.

Run from the repository root after changing dependencies:

    python scripts/third_party_notices.py          (writes the file)
    python scripts/third_party_notices.py --check  (fails if it is out of date; CI)
"""

import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
APP = ROOT / "app"
OUT = ROOT / "THIRD-PARTY-NOTICES.txt"
TARGET = "x86_64-pc-windows-msvc"

# License of the Microsoft.Web.WebView2 NuGet package, which ships the static loader
# (LICENSE.txt in the package; webview2-com-sys carries the library without it).
WEBVIEW2_LOADER = """Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * The name of Microsoft Corporation, or the names of its contributors
may not be used to endorse or promote products derived from this
software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
"""

# Crates published without their license file: the text from their repository.
WEBVIEW2_RS = """MIT License

Copyright (c) 2021 Bill Avery

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""  # https://github.com/wravery/webview2-rs/blob/main/LICENSE
SUPPLIED = {"webview2-com": WEBVIEW2_RS, "webview2-com-sys": WEBVIEW2_RS}

# Of a crate's license choices, the one whose text is given (all allow this use).
PREFERRED = ["MIT", "BSD-3-Clause", "Apache-2.0"]
# File names that hold each license's text, checked in order.
FILES = {
    "MIT": ["LICENSE-MIT", "LICENSE-MIT.md", "license-mit", "LICENSE"],
    "BSD-3-Clause": ["LICENSE", "LICENSE.txt", "LICENSE.md", "COPYING"],
    "Apache-2.0": ["LICENSE-APACHE", "license-apache-2.0", "LICENSE"],
    "Unicode-3.0": ["LICENSE-UNICODE", "LICENSE"],
}


def cargo(*args):
    return subprocess.run(
        ["cargo", *args], cwd=APP, check=True, capture_output=True, text=True
    ).stdout


def crates_in_exe():
    """(name, version) of each crate compiled into the exe, Fermata itself left out."""
    tree = cargo(
        "tree", "--locked", "-e", "normal,no-proc-macro", "--target", TARGET,
        "--prefix", "none", "--format", "{p}",
    )
    found = set()
    for line in tree.splitlines():
        name, version = line.split()[:2]
        if name != "fermata":
            found.add((name, version.lstrip("v")))
    return sorted(found)


def choose(expression):
    """The licenses whose texts must be given, from an SPDX expression such as
    "(MIT OR Apache-2.0) AND Unicode-3.0": one choice of each AND part."""
    parts = [part.strip(" ()") for part in expression.replace("/", " OR ").split(" AND ")]
    chosen = []
    for part in parts:
        options = [option.strip(" ()") for option in part.split(" OR ")]
        best = next((name for name in PREFERRED if name in options), options[0])
        chosen.append(best)
    return chosen


def license_text(crate, folder, name):
    for file in FILES.get(name, ["LICENSE"]):
        path = folder / file
        if path.is_file():
            text = path.read_text(encoding="utf-8").replace("\r\n", "\n").strip()
            return text + "\n"
    if crate in SUPPLIED:
        return SUPPLIED[crate]
    raise SystemExit(f"No {name} license text in {folder}")


def notices():
    metadata = json.loads(cargo("metadata", "--locked", "--format-version", "1"))
    packages = {(p["name"], p["version"]): p for p in metadata["packages"]}
    texts = {}  # text -> crates it covers
    for key in crates_in_exe():
        package = packages[key]
        folder = pathlib.Path(package["manifest_path"]).parent
        for name in choose(package["license"]):
            texts.setdefault(license_text(key[0], folder, name), []).append(f"{key[0]} {key[1]}")
    own = (ROOT / "LICENSE").read_text(encoding="utf-8").replace("\r\n", "\n").strip()

    rule = "=" * 78
    out = [
        "Fermata.exe contains Fermata's own code and the code listed below. Each part",
        "is under the license given with it.",
        "",
        rule,
        "Fermata",
        rule,
        "",
        own,
        "",
        rule,
        "Microsoft WebView2 loader (WebView2LoaderStatic.lib, Microsoft.Web.WebView2)",
        rule,
        "",
        WEBVIEW2_LOADER.strip(),
        "",
    ]
    for text, crates in sorted(texts.items(), key=lambda item: item[1]):
        out += [rule, "Rust crates: " + ", ".join(crates), rule, "", text.strip(), ""]
    return "\n".join(out) + "\n"


def main():
    text = notices()
    if "--check" in sys.argv:
        # Line endings aside: Git may convert them on checkout.
        current = OUT.read_bytes().replace(b"\r\n", b"\n") if OUT.is_file() else b""
        if current != text.encode("utf-8"):
            raise SystemExit(
                "THIRD-PARTY-NOTICES.txt is out of date: run python scripts/third_party_notices.py"
            )
        print("THIRD-PARTY-NOTICES.txt is up to date.")
    else:
        OUT.write_bytes(text.encode("utf-8"))
        print(f"Wrote {OUT.name}.")


if __name__ == "__main__":
    main()
