#!/bin/sh
set -e
here="$(cd "$(dirname "$0")/.." && pwd)"
python3 -I - "$here/library" <<'PY'
from pathlib import Path
import hashlib, json, sys

root = Path(sys.argv[1])
if root.is_symlink():
    sys.exit("素材库不能包含符号链接")
digest = hashlib.sha256()
for path in sorted(root.rglob("*")):
    if path.is_symlink():
        sys.exit("素材库不能包含符号链接")
    digest.update(path.relative_to(root).as_posix().encode() + b"\0")
    if path.is_file():
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    elif not path.is_dir():
        sys.exit("素材库只能包含普通文件和目录")
if digest.hexdigest() != "86db760b64938b31ed72fa3d4fbb3fc96f3dab29e2da7e040a13a640fb0945d6":
    sys.exit("公开素材库 SHA256 不对，请检查是否有多余、缺失或改动的文件")
index = json.loads((root / "index.json").read_text(encoding="utf-8"))
for kind in ("music", "sfx"):
    for item in index[kind]:
        name = item["file"]
        path = root / kind / name
        if path.name != name or not path.is_file():
            sys.exit(f"素材缺失或文件名无效：{name}")
        if hashlib.sha256(path.read_bytes()).hexdigest() != item["sha256"]:
            sys.exit(f"素材 SHA256 不对：{name}")
PY
