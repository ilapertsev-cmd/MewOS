"""Include upstream license texts for Rust dependencies used in this build."""
import json
import subprocess
from pathlib import Path

packages = {}
for manifest in ["Cargo.toml","apps/fetch/Cargo.toml","apps/desktop/Cargo.toml"]:
    meta = subprocess.check_output([
        "cargo","metadata","--format-version","1","--filter-platform",
        "x86_64-unknown-none","--locked","--manifest-path",manifest,
    ])
    for pkg in json.loads(meta)["packages"]:
        if pkg["source"]:
            packages[pkg["name"],pkg["version"]] = pkg

with Path("build/iso/NOTICES.txt").open("w") as out:
    for name in ["LICENSE","docs/OFL-NotoSansMono.txt","build/html5gum/LICENSE","build/limine/LICENSE"]:
        print(name,Path(name).read_text(),sep="\n",file=out)
    for key,pkg in sorted(packages.items()):
        root = Path(pkg["manifest_path"]).parent
        print("\n",*key,pkg["license"],pkg["repository"],file=out)
        for path in sorted(root.iterdir()):
            if path.name.upper().startswith(("LICENSE","LICENCE","COPYING","NOTICE")) and path.is_file():
                print(path.read_text(errors="replace"),file=out)
