"""Identify a host-prepared, immutable snapshot from the pinned Lean release."""
import hashlib
from pathlib import Path
import sys

root = Path(sys.argv[1])
h = hashlib.sha256(b"leap-source-1\n4.37.0\n8ace68f13a4e75a6379035dc8cb6366221ca8c1d\n")
for p in [root / "parse.jsonl", *sorted((root / "snap").iterdir())]:
    h.update(p.relative_to(root).as_posix().encode() + b"\x00")
    h.update(p.stat().st_size.to_bytes(8, "little"))
    with p.open("rb") as f:
        while block := f.read(256 * 1024):
            h.update(block)
print(h.hexdigest())
