"""Reproduce the no_std port from an authenticated-by-digest crates.io archive."""
from hashlib import sha256
from pathlib import Path
import io
import tarfile
import urllib.request

version = "0.9.2"
digest = "2ab2ccf7fd3df0a813616f38ff8f557cdae34f06664ceb81a67241cc54bc2626"
root = Path("build/html5gum")
root.mkdir(exist_ok=True, parents=True)
archive = root / "upstream.crate"
if not archive.exists():
    url = f"https://static.crates.io/crates/html5gum/html5gum-{version}.crate"
    with urllib.request.urlopen(url,timeout=45) as response:
        archive.write_bytes(response.read())
data = archive.read_bytes()
if sha256(data).hexdigest() != digest:
    raise ValueError("unexpected html5gum archive")
with tarfile.open(fileobj=io.BytesIO(data)) as tar:
    for member in tar:
        name = member.name.split("/", 1)[-1]
        if not member.isfile() or not (name.startswith("src/") or name in ("LICENSE","README.md")):
            continue
        out = root / name
        out.parent.mkdir(exist_ok=True, parents=True)
        code = tar.extractfile(member).read().decode()
        if name.endswith(".rs"):
            if name == "src/reader.rs":
                code = code.split("/// A [`IoReader`]")[0] + code[code.index("/// Split `haystack`"):]
                code = code.replace("use std::cmp::min;","")
                code = code.replace("use std::io::{self, Read};","").replace("use std::fs::File;","")
            code = code.replace("std::collections::","alloc::collections::").replace("std::","core::")
            if name == "src/lib.rs":
                code = "#![no_std]\n" + code.replace("IoReader, ","").replace(
                    "mod arrayvec;", "extern crate alloc;\nmod arrayvec;")
            else:
                code += "\n#[allow(unused_imports)] use alloc::{borrow::ToOwned, string::String, vec::Vec, boxed::Box};\n"
        out.write_text(code)
(root / "Cargo.toml").write_text(f"""[package]
name = "html5gum"
version = "{version}"
edition = "2021"
license = "MIT"
[features]
html5ever = []
jetscii = []
afl-ijon = []
""")
