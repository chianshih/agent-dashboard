"""Build a per-machine Ubuntu prototype without installing anything."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
APP = "agent-dashboard"
DESKTOP = "local.michael.dashboard"
VERSION = tomllib.loads((ROOT / "src-tauri/Cargo.toml").read_text())["package"]["version"] + "~prototype.2"


def output(*args, cwd=ROOT):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


SUPPLEMENTS = {
    "alloc-stdlib-0.3.0": "alloc-stdlib-0.3.0.txt",
    "dlopen2-0.8.2": "dlopen2-0.8.2.txt",
    "dlopen2_derive-0.4.3": "dlopen2-0.8.2.txt",
    "selectors-0.41.0": "MPL-2.0.txt",
}


def license_texts(directory, label, extra=None):
    files = [path for path in sorted(directory.iterdir()) if path.is_file()
             and path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE"))]
    if extra:
        files.append(ROOT / "licenses" / extra)
    if not extra and not any(path.name.upper().startswith(("LICEN", "COPYING")) for path in files):
        raise ValueError(f"Missing license for {label}")
    for path in files:
        text = path.read_text()
        if not text.strip():
            raise ValueError(f"Empty notice for {label}")
        yield label, text


def notices(doc):
    packages = json.loads((ROOT / "package-lock.json").read_text())["packages"]
    for name, info in sorted(packages.items()):
        if not name or info.get("dev"):
            continue
        # PDF.js uses these optional native bindings only in Node.
        if name.startswith("node_modules/@napi-rs/canvas"):
            continue
        directory = ROOT / name
        manifest = json.loads((directory / "package.json").read_text())
        if manifest["version"] != info["version"]:
            raise ValueError(f"Version mismatch for {name}. Run npm ci.")
        label = f"{manifest['name']} {manifest['version']}"
        if manifest["name"] in {"fastdom", "strictdom"}:
            # These packages ship the MIT text at the end of README.md.
            text = (directory / "README.md").read_text().partition("## License")[2]
            if "Permission is hereby granted" not in text:
                raise ValueError(f"Missing license for {label}")
            yield label, text.strip()
        else:
            yield from license_texts(directory, label)

    rust = Path(output("rustc", "--print", "sysroot")) / "share/doc/rust/COPYRIGHT-library.html"
    shutil.copyfile(rust, doc / rust.name)
    cargo = ["--locked", "--offline", "--manifest-path", "src-tauri/Cargo.toml",
             "--features", "tauri/custom-protocol"]
    tree = output("cargo", "tree", *cargo, "--edges", "normal", "--prefix", "none", "--format", "{p}")
    deps = {(row.split()[0], row.split()[1][1:]) for row in tree.splitlines()[1:]}
    host = next(line.split()[1] for line in output("rustc", "-vV").splitlines() if line.startswith("host:"))
    meta = json.loads(output("cargo", "metadata", *cargo, "--format-version", "1", "--filter-platform", host))
    crates = {(p["name"], p["version"]): p for p in meta["packages"]}
    lock = tomllib.loads((ROOT / "src-tauri/Cargo.lock").read_text())
    checksums = {(p["name"], p["version"]): p.get("checksum") for p in lock["package"]}
    for key in sorted(deps):
        crate = crates[key]
        directory = Path(crate["manifest_path"]).parent
        name = "-".join(key)
        label = f"{name} ({crate['license']})"
        yield from license_texts(directory, label, SUPPLEMENTS.get(name))
        if "MPL-2.0" in crate["license"]:
            archive = directory.parents[2] / "cache" / directory.parent.name / f"{name}.crate"
            data = archive.read_bytes()
            if hashlib.sha256(data).hexdigest() != checksums[key]:
                raise ValueError(f"Source checksum mismatch for {name}")
            (doc / "mpl-source").mkdir(exist_ok=True)
            (doc / "mpl-source" / archive.name).write_bytes(data)


def package(temp):
    arch = output("dpkg", "--print-architecture")
    dest = ROOT / "release"
    dest.mkdir(exist_ok=True)
    # GitHub replaces ~ in uploaded filenames. Keep the checksum portable.
    filename_version = VERSION.replace("~", ".")
    deb = dest / f"{APP}_{filename_version}_{arch}.deb"
    stage = temp / "debian" / APP
    control = stage / "DEBIAN"
    control.mkdir(parents=True)
    control.chmod(0o755)
    usr = stage / "usr"
    binary = usr / "bin" / APP
    target = Path(os.environ.get("CARGO_TARGET_DIR", "src-tauri/target"))
    files = {
        binary: target / "release/claude-dashboard",
        usr / f"share/applications/{DESKTOP}.desktop": Path(f"scripts/{DESKTOP}.desktop"),
        usr / f"share/icons/hicolor/scalable/apps/{DESKTOP}.svg": Path("src-tauri/icons/agent-dashboard.svg"),
        usr / f"share/icons/hicolor/256x256/apps/{DESKTOP}.png": Path("src-tauri/icons/icon.png"),
    }
    for dst, src in files.items():
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / src, dst)
        dst.chmod(0o755 if dst == binary else 0o644)
    subprocess.run(["desktop-file-validate", usr / f"share/applications/{DESKTOP}.desktop"], check=True)
    subprocess.run([binary, "--version"], check=True)
    doc = usr / "share/doc" / APP
    doc.mkdir(parents=True)
    licenses = {}
    for package_name, text in notices(doc):
        licenses.setdefault(text, []).append(package_name)
    with (doc / "copyright").open("w") as f:
        for name in ("NOTICE", "LICENSE", "THIRD_PARTY_NOTICES.md"):
            print((ROOT / name).read_text(), file=f)
        for text, names in licenses.items():
            print("\n" + ", ".join(names) + "\n" + text, file=f)
    (temp / "debian/control").write_text(f"Source: {APP}\nSection: devel\nPriority: optional\n\nPackage: {APP}\nArchitecture: any\n")
    deps = output("dpkg-shlibdeps", "-O", f"-e{binary}", cwd=temp)
    libraries = next(line.split("=", 1)[1] for line in deps.splitlines() if line.startswith("shlibs:Depends="))
    # unixepoch() and tmux client capabilities are runtime requirements.
    dependencies = [dep for dep in libraries.split(", ") if not dep.startswith("libsqlite3-0 ")]
    dependencies += ["libsqlite3-0 (>= 3.38)", "tmux (>= 3.4)", "git", "coreutils"]
    (control / "control").write_text(f"""Package: {APP}
Version: {VERSION}
Section: devel
Priority: optional
Architecture: {arch}
Maintainer: Agent Dashboard <54933574+chianshih@users.noreply.github.com>
Installed-Size: {output('du', '-sk', usr).split()[0]}
Depends: {', '.join(dependencies)}
Recommends: libnotify-bin, xdg-utils
Description: Desktop workspace for Claude Code and Codex (prototype)
 Manage terminal sessions, project memory and delegated tasks.
 Install and authenticate your preferred AI CLI separately.
""")
    subprocess.run(["dpkg-deb", "--root-owner-group", "--build", stage, deb], check=True)
    digest = hashlib.sha256(deb.read_bytes()).hexdigest()
    Path(str(deb) + ".sha256").write_text(f"{digest}  {deb.name}\n")
    print(deb)


if __name__ == "__main__":
    os.chdir(ROOT)
    os.umask(0o022)
    flags = os.environ.get("RUSTFLAGS", "")
    os.environ["RUSTFLAGS"] = f"{flags} --remap-path-prefix={Path.home()}=/build".strip()
    subprocess.run(["npm", "run", "tauri", "build", "--", "--no-bundle"], check=True)
    with tempfile.TemporaryDirectory() as directory:
        package(Path(directory))
