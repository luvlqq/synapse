"""Pack only the three portable tools and the server guides."""

import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile


def package(target):
    cpu = {"amd64": "x86_64", "aarch64": "arm64"}.get(
        platform.machine().lower(), platform.machine().lower()
    )
    system = platform.system().lower()
    if target != f"{system}-{cpu}":
        raise SystemExit(f"Wrong host for {target}: {system}-{cpu}")
    info = subprocess.check_output(["cargo", "metadata", "--locked", "--format-version=1", "--no-deps"])
    versions = {p["version"] for p in json.loads(info)["packages"]
                if p["name"] in ("synapse-core", "synapse-server")}
    version, = versions
    name = f"Synapse-{version}-{target}"
    release = Path("target/release")
    ext = ".exe" if system == "windows" else ""
    with tempfile.TemporaryDirectory() as work:
        root = Path(work) / name
        root.mkdir()
        for tool in ("synapse-server", "synapse-check", "synapse-mcp"):
            shutil.copy(release / (tool + ext), root)
        subprocess.run([root / ("synapse-server" + ext), "--help"], check=True)
        repo = f"https://github.com/luvlqq/synapse/blob/v{version}"
        for suffix in (".md", ".ru.md"):
            guide = Path(f"server/README{suffix}").read_text(encoding="utf-8")
            guide = guide.replace("(README.", "(SERVER.").replace("(../README.", f"({repo}/README.")
            (root / f"SERVER{suffix}").write_text(guide, encoding="utf-8")
        fmt = "zip" if system == "windows" else "gztar"
        print(shutil.make_archive(str(release / name), fmt, work, name))


if __name__ == "__main__":
    package(sys.argv[1])
