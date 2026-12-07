"""Package the current source for the macOS double-click builder."""

import os
from pathlib import Path
import stat
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

root = Path(__file__).resolve().parents[2]
name = "Scripter-Mac-byg-selv"
launcher = "Byg Scripter.command"


def sources():
    env = os.environ.copy()
    if not (root / ".git").exists():
        env["GIT_DIR"] = str(root / "plan/github-cli/scripter.git")
        env["GIT_WORK_TREE"] = str(root)
        env["GIT_INDEX_FILE"] = str(root / "plan/asset-check.index")
    files = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard",
         "--", "apps", "assets", "crates", "contributors", "docs", "packaging",
         "xtask", ".cargo", "Cargo.toml", "Cargo.lock", "rustfmt.toml",
         "clippy.toml", "craft-i18n.rev", "README.md", "ROADMAP.md", "LICENSE-APACHE",
         "LICENSE-MIT", "NOTICE", "ATTRIBUTION.md"],
        cwd=root,
        env=env,
    )
    return sorted(set(files.decode("utf-8").split("\0")) - {""})


def add(archive, path, data, executable=False):
    entry = ZipInfo(path)
    entry.create_system = 3
    entry.external_attr = (stat.S_IFREG | (0o755 if executable else 0o644)) << 16
    archive.writestr(entry, data, compress_type=ZIP_DEFLATED)


paths = sources()
assert "crates/engine/src/screenplay/transfer.rs" in paths, "Missing screenplay formatting source"
output = root / "dist" / f"{name}.zip"
output.parent.mkdir(exist_ok=True)
temp = output.with_suffix(".tmp")
with ZipFile(temp, "w") as archive:
    for relative in paths:
        file = root / relative
        if not file.is_file() or file.is_symlink() or file.name == launcher:
            continue
        data = file.read_bytes()
        if file.suffix == ".sh":
            data = data.replace(b"\r\n", b"\n")
        add(archive, f"{name}/Scripter/{relative}", data, file.suffix == ".sh")
    script = (Path(__file__).parent / launcher).read_bytes().replace(b"\r\n", b"\n")
    add(archive, f"{name}/{launcher}", script, executable=True)
    add(archive, f"{name}/LÆS MIG.txt", """Pak ZIP-filen ud på din Mac.
Dobbeltklik på Byg Scripter.command og vælg en mappe.
Hvis Apple beder om at installere udviklerværktøjer, godkend installationen.
Åbn Byg Scripter.command igen, når Apples installation er færdig.
Lad Terminal stå åben. Første byg kræver internet og kan tage tid.
Finder viser Scripter.app, når bygget er færdigt.
Læs Scripter/packaging/macos/UPDATES.md for at bygge med automatiske opdateringer.
Ved opdatering åbner du den nye ZIP og vælger samme mappe igen.
Luk den gamle Scripter inden opdateringen.
""".encode("utf-8"))
with ZipFile(temp) as archive:
    assert archive.testzip() is None
    assert archive.getinfo(f"{name}/{launcher}").external_attr >> 16 & 0o111
assert temp.stat().st_size < 60_000_000, "The ZIP exceeds 60 MB"
temp.replace(output)
print(f"{output} ({output.stat().st_size:,} bytes)")
