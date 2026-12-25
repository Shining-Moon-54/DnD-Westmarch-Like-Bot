"""Tests for the packaging scripts: python -m unittest discover -s scripts -p "test_*.py" """
import pathlib
import re
import tempfile
import unittest
import zipfile

import package
import release_notes
import verify_release


class PackagingTest(unittest.TestCase):
    def test_links_inside_the_zip_work(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = pathlib.Path(tmp) / "westmarch"
            binary.write_bytes(b"test")
            archive = package.build_archive(binary, "linux-x86_64", pathlib.Path(tmp) / "dist")
            verify_release.verify_archive(archive, "linux-x86_64")
            with zipfile.ZipFile(archive) as z:
                names = set(z.namelist())
                for guide in ("INSTALL-DE.md", "INSTALL-EN.md"):
                    self.check_links(z.read(guide).decode("utf-8"), names)

    def check_links(self, text, names):
        links = package.MARKDOWN_LINK.findall(text)
        self.assertGreater(len(links), 5)
        self.assertIn("bootstrap.example.toml", links)
        own_files = re.compile(re.escape(package.REPOSITORY) + r"/blob/[0-9a-f]{40}/([^#]+)")
        for link in links:
            repository_file = own_files.match(link)
            if repository_file:
                self.assertTrue((package.ROOT / repository_file.group(1)).is_file(), link)
            elif not link.startswith(("https://", "#")):
                self.assertIn(link.split("#")[0], names)

    def test_links_inside_the_repository_work(self):
        for file in package.ROOT.glob("**/*.md"):
            if {"target", "node_modules", "dist"} & set(file.relative_to(package.ROOT).parts):
                continue
            for link in package.MARKDOWN_LINK.findall(file.read_text(encoding="utf-8")):
                if not re.match(r"[a-z]+:|#", link):
                    target = file.parent / link.split("#")[0]
                    self.assertTrue(target.exists(), f"{file}: {link}")

    def test_release_notes_use_only_their_own_section(self):
        text = "# Log\n\n## 1.0.0-rc.1\n\n- old\n\n## 1.0.0 — Core\n\n- new\n\n## 0.9.0\n\n- older\n"
        self.assertEqual(release_notes.section(text, "1.0.0"), "- new")
        with self.assertRaises(SystemExit):
            release_notes.section(text, "2.0.0")
        current = (package.ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
        self.assertTrue(release_notes.section(current, package.read_version()))


if __name__ == "__main__":
    unittest.main()
