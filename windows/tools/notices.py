"""Collect upstream license notices for a portable Windows build."""
import json
from pathlib import Path
from shutil import copyfile
import subprocess
import sys


def command(*args):
    return subprocess.check_output(args, text=True, encoding="utf-8").strip()


def collect(output, target):
    metadata = json.loads(command(
        "cargo", "metadata", "--locked", "--format-version=1", "--filter-platform", target
    ))
    output.mkdir(parents=True, exist_ok=True)
    font_notice = Path(__file__).resolve().parents[1] / "assets" / "RafuCJK-OFL.txt"
    copyfile(font_notice, output / font_notice.name)
    entries = [
        "Rust packages in the Windows dependency graph, including build and optional dependencies.",
        "Some packages use the common license texts in the Rust directory.",
        "",
    ]
    for package in sorted(metadata["packages"], key=lambda p: p["name"]):
        if package["name"] == "rafu":
            continue
        name = package["name"] + "-" + package["version"]
        location = Path(package["manifest_path"]).parent
        entries.append("  ".join((
            name, package["license"] or "", ", ".join(package["authors"]),
            package["repository"] or "",
        )))
        files = [p for p in location.iterdir() if p.is_file() and
                 p.name.lower().startswith(("license", "copyright", "notice", "copying", "unlicense"))]
        if package["name"] == "epaint_default_fonts":
            files.extend((location / "fonts").glob("*.txt"))
        for source in files:
            directory = output / name
            directory.mkdir(exist_ok=True)
            copyfile(source, directory / source.name)
    (output / "DEPENDENCIES.txt").write_text("\n".join(entries) + "\n", encoding="utf-8")
    rust = Path(command("rustc", "--print", "sysroot")) / "share/doc/rust"
    dest = output / "Rust"
    dest.mkdir(exist_ok=True)
    for source in list((rust / "licenses").glob("*")) + [rust / "COPYRIGHT-library.html"]:
        if source.is_file():
            copyfile(source, dest / source.name)


if __name__ == "__main__":
    collect(Path(sys.argv[1]), sys.argv[2])
