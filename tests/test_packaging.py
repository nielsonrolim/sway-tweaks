"""O empacotamento do Sway Tweaks: o debian/, o PKGBUILD, o install-tree.sh, a versão e o PKGBUILD do OBS.

Rode com o python do sistema, da raiz do repositório:  /usr/bin/python3 -m unittest discover -s tests"""

import hashlib
from datetime import datetime
import importlib.util
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def control_paragraph(kind):
    """O parágrafo `Source` ou `Package` do debian/control."""
    for paragraph in (ROOT / "debian/control").read_text(encoding="utf-8").split("\n\n"):
        if re.search(rf"^{kind}: sway-tweaks$", paragraph, re.M):
            return {m.group(1): m.group(2).replace("\n ", " ") for m in re.finditer(r"^([A-Za-z-]+): (.*(?:\n .*)*)", paragraph, re.M)}
    raise AssertionError(name)


def relation_names(value):
    return {re.split(r"[ (|<>=]", part.strip())[0] for part in (value or "").replace("\n", " ").split(",") if part.strip()
            and not part.strip().startswith("$")}


def arch_fields():
    code = 'source "$1"; printf "D %s\\n" "${depends[@]}"; printf "M %s\\n" "${makedepends[@]}"; for o in "${optdepends[@]}"; do printf "O %s\\n" "${o%%:*}"; done; printf "L %s\\n" "${license[@]}"'
    out = subprocess.run(["bash", "-c", code, "_", str(ROOT / "packaging/arch/PKGBUILD")], capture_output=True, text=True, check=True).stdout
    fields = {}
    for line in out.splitlines():
        fields.setdefault(line[0], set()).add(line[2:])
    return fields


class DependenciesTests(unittest.TestCase):
    def test_autotiling_is_only_suggested(self):
        # O ajuste da organização automática usa o autotiling da distro, se estiver instalado: nunca uma dependência
        package = control_paragraph("Package")
        self.assertIn("autotiling", relation_names(package["Suggests"]))
        for field in ("Depends", "Pre-Depends", "Recommends"):
            self.assertNotIn("autotiling", relation_names(package.get(field)))
        arch = arch_fields()
        self.assertIn("autotiling", arch["O"])
        self.assertNotIn("autotiling", arch["D"] | arch["M"])

    def test_it_needs_sway_and_nothing_of_the_swaydesk(self):
        # O app é instalável sozinho, num Sway puro: depende do sway (swaymsg e --validate) e de mais nada nosso
        self.assertIn("sway", relation_names(control_paragraph("Package")["Depends"]))
        self.assertIn("sway", arch_fields()["D"])
        text = (ROOT / "debian/control").read_text(encoding="utf-8") + (ROOT / "packaging/arch/PKGBUILD").read_text(encoding="utf-8")
        self.assertNotRegex(text, r"swaydesk")

    def test_the_build_needs_gettext_for_the_translations(self):
        self.assertIn("gettext", relation_names(control_paragraph("Source")["Build-Depends"]))
        self.assertIn("gettext", arch_fields()["M"])

    def test_arch_lists_what_the_binary_links_directly(self):
        # O namcap (conferido na 0.1.0): a glibc, a libgcc e o glib2 além do gtk4, e o hicolor-icon-theme do ícone
        self.assertTrue({"gtk4", "glib2", "glibc", "libgcc", "hicolor-icon-theme", "sway"} <= arch_fields()["D"])

    def test_the_debian_changelog_leaves_room_for_a_snapshot(self):
        # O snapshot entra no topo com a data do commit: a entrada da versão tem de ser mais antiga (o lintian)
        text = (ROOT / "debian/changelog").read_text(encoding="utf-8")
        released = datetime.strptime(re.search(r">  (.*\+0000)", text).group(1), "%a, %d %b %Y %H:%M:%S %z")
        commit = int(subprocess.run(["git", "-C", str(ROOT), "log", "-1", "--format=%ct"], capture_output=True, text=True, check=True).stdout)
        self.assertLess(released.timestamp(), commit)

    def test_the_debian_changelog_and_the_metainfo_release_share_the_day(self):
        text = (ROOT / "debian/changelog").read_text(encoding="utf-8")
        released = datetime.strptime(re.search(r">  (.*\+0000)", text).group(1), "%a, %d %b %Y %H:%M:%S %z")
        metainfo = next((ROOT / "data").glob("*.metainfo.xml")).read_text(encoding="utf-8")
        self.assertEqual(released.date().isoformat(), re.search(r'<release version="[^"]+" date="([^"]+)"', metainfo).group(1))

    def test_the_description_fits_80_columns(self):
        for line in (ROOT / "debian/control").read_text(encoding="utf-8").splitlines():
            self.assertLessEqual(len(line), 80, line)

    def test_the_license_is_mit_everywhere(self):
        self.assertIn("MIT", arch_fields()["L"])
        self.assertIn("License: MIT", (ROOT / "debian/copyright").read_text(encoding="utf-8"))
        self.assertTrue((ROOT / "LICENSE").read_text(encoding="utf-8").startswith("MIT License"))


class ArchBuildTests(unittest.TestCase):
    def test_the_target_folder_is_pinned_where_package_reads_the_binary(self):
        # Com CARGO_TARGET_DIR no ambiente de quem constrói (os contêineres), o binário iria para outro lugar e o
        # package() instalaria um velho ou falharia: o PKGBUILD fixa a pasta, como as diretrizes de Rust do Arch
        pkgbuild = (ROOT / "packaging/arch/PKGBUILD").read_text(encoding="utf-8")
        for function in ("prepare", "build", "check"):
            body = pkgbuild.split(f"{function}() {{\n", 1)[1].split("\n}", 1)[0]
            self.assertIn("export CARGO_TARGET_DIR=target", body, function)
        self.assertIn('"$PWD/target/release"', pkgbuild.split("package() {", 1)[1])

    def test_make_orig_keeps_the_cargo_vendor_errors(self):
        text = (ROOT / "packaging/make-orig.sh").read_text(encoding="utf-8")
        self.assertNotIn("2>/dev/null", text)


class InstallTreeTests(unittest.TestCase):
    def run_install(self, root):
        dest, bin = root / "dest", root / "bin"
        bin.mkdir()
        (bin / "sway-tweaks").write_text("#!/bin/sh\n", encoding="utf-8")
        subprocess.run([str(ROOT / "packaging/install-tree.sh"), str(dest), str(bin)], check=True, capture_output=True)
        return sorted(p.relative_to(dest).as_posix() for p in dest.rglob("*") if p.is_file())

    def test_the_binary_and_the_app_data_are_installed(self):
        with tempfile.TemporaryDirectory() as tmp:
            files = self.run_install(Path(tmp))
        self.assertIn("usr/bin/sway-tweaks", files)
        # O que o app traz: o .desktop, o metainfo, o ícone e uma tradução por língua do po/LINGUAS
        ident = "io.github.nielsonrolim.SwayTweaks"
        self.assertIn(f"usr/share/applications/{ident}.desktop", files)
        self.assertIn(f"usr/share/metainfo/{ident}.metainfo.xml", files)
        self.assertIn(f"usr/share/icons/hicolor/scalable/apps/{ident}.svg", files)
        self.assertIn("usr/share/man/man1/sway-tweaks.1", files)
        for lang in (ROOT / "po/LINGUAS").read_text(encoding="utf-8").split():
            self.assertIn(f"usr/share/locale/{lang}/LC_MESSAGES/sway-tweaks.mo", files)

    def test_the_sources_list_names_files_that_exist(self):
        listed = subprocess.run([str(ROOT / "packaging/install-tree.sh"), "--sources"], check=True, capture_output=True, text=True).stdout.split()
        self.assertTrue({"Cargo.toml", "Cargo.lock", "LICENSE", "sway-tweaks", "sway-tweaks-logic", "data", "po"} <= set(listed))
        for name in listed:
            self.assertTrue((ROOT / name).exists(), name)
        # O debian/, os testes e as ferramentas do repositório não vão no tarball público
        self.assertFalse({"debian", "tests", "tools"} & set(listed))


class VersionTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)
        (self.repo / "packaging").mkdir()
        shutil.copy(ROOT / "packaging/version.sh", self.repo / "packaging/version.sh")
        (self.repo / "Cargo.toml").write_text('[workspace.package]\nversion = "0.3.4"\n', encoding="utf-8")
        (self.repo / "debian").mkdir()
        (self.repo / "debian/changelog").write_text("old\n", encoding="utf-8")
        env = {**os.environ, "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid", "GIT_COMMITTER_NAME": "t",
               "GIT_COMMITTER_EMAIL": "t@example.invalid", "GIT_AUTHOR_DATE": "2026-12-06T10:20:30Z", "GIT_COMMITTER_DATE": "2026-12-06T10:20:30Z"}
        self.git = lambda *a: subprocess.run(["git", "-C", str(self.repo), *a], check=True, capture_output=True, text=True, env=env).stdout.strip()
        self.git("init", "-q")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "x")

    def version(self, *args):
        return subprocess.run([str(self.repo / "packaging/version.sh"), *args], check=True, capture_output=True, text=True).stdout.strip()

    def test_a_snapshot_is_below_the_release(self):
        sha = self.git("rev-parse", "--short=7", "HEAD")
        self.assertEqual(self.version(), f"0.3.4~git20261206102030.{sha}")
        self.assertEqual(self.version("arch"), f"0.3.4git20261206102030.g{sha}")

    def test_the_tag_is_the_release(self):
        self.git("tag", "v0.3.4")
        self.assertEqual((self.version(), self.version("arch")), ("0.3.4", "0.3.4"))

    def test_the_changelog_gets_the_snapshot_on_top_and_a_release_none(self):
        log = self.repo / "debian/changelog"
        self.version("changelog", str(log))
        text = log.read_text(encoding="utf-8")
        self.assertTrue(text.startswith("sway-tweaks (0.3.4~git20261206102030."), text)
        self.assertTrue(text.endswith("old\n"))
        self.git("tag", "v0.3.4")
        log.write_text("old\n", encoding="utf-8")
        self.version("changelog", str(log))
        self.assertEqual(log.read_text(encoding="utf-8"), "old\n")


class ObsPkgbuildTests(unittest.TestCase):
    def load(self):
        spec = importlib.util.spec_from_file_location("pkgbuild", ROOT / "packaging/obs/pkgbuild.py")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    def test_it_points_the_pkgbuild_at_the_orig_tarball(self):
        with tempfile.TemporaryDirectory() as tmp:
            tarball = Path(tmp, "sway-tweaks_0.1.0~git20261206102030.abcdef0.orig.tar.xz")
            tarball.write_bytes(b"x")
            text = self.load().render((ROOT / "packaging/arch/PKGBUILD").read_text(encoding="utf-8"), "0.1.0git20261206102030.gabcdef0", tarball)
        self.assertIn("pkgver=0.1.0git20261206102030.gabcdef0\n", text)
        self.assertIn(f"sha256sums=('{hashlib.sha256(b'x').hexdigest()}')", text)
        self.assertIn("_src=sway-tweaks-0.1.0~git20261206102030.abcdef0\n", text)
        self.assertIn("source=('sway-tweaks_0.1.0~git20261206102030.abcdef0.orig.tar.xz')", text)

    def test_it_refuses_a_pkgbuild_that_changed_shape(self):
        with tempfile.TemporaryDirectory() as tmp:
            tarball = Path(tmp, "sway-tweaks_0.1.0.orig.tar.xz")
            tarball.write_bytes(b"x")
            with self.assertRaises(ValueError):
                self.load().render("pkgver=0.1.0\n", "0.1.0", tarball)


class TranslationTests(unittest.TestCase):
    def test_po_update_reads_every_source_with_a_translated_text(self):
        line = re.search(r"-o po/sway-tweaks\.pot (.*)", (ROOT / "po/update").read_text(encoding="utf-8")).group(1)
        read = {path for pattern in line.split() for path in ROOT.glob(pattern)}
        used = {p for p in (ROOT / "sway-tweaks/src").rglob("*.rs") if re.search(r'\btr\("', p.read_text(encoding="utf-8"))}
        self.assertTrue(used)
        self.assertEqual(used - read, set())


class FilesTests(unittest.TestCase):
    def test_the_scripts_are_executable_and_the_rules_too(self):
        for name in ("packaging/version.sh", "packaging/install-tree.sh", "packaging/make-orig.sh", "packaging/obs/make-source.sh", "debian/rules"):
            self.assertTrue(os.access(ROOT / name, os.X_OK), name)

    def test_the_debian_changelog_is_a_native_looking_release_with_a_revision(self):
        first = (ROOT / "debian/changelog").read_text(encoding="utf-8").splitlines()[0]
        self.assertRegex(first, r"^sway-tweaks \([0-9]+\.[0-9]+\.[0-9]+-1\) unstable; urgency=")
        version = re.search(r"\(([0-9.]+)-1\)", first).group(1)
        cargo = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M).group(1)
        self.assertEqual(version, cargo)
        self.assertIn(f"pkgver={cargo}\n", (ROOT / "packaging/arch/PKGBUILD").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
