import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from corpus import word_references, TOOLS


class WordCacheTests(unittest.TestCase):
    def test_stale_reference_cannot_count_as_pass(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root/"a.docx").write_bytes(b"source")
            (root/"a.pdf").write_bytes(b"pdf")
            key = hashlib.sha256(b"source" + (TOOLS/"word-batch.ps1").read_bytes()).hexdigest()
            row = {"status":"ok", "pdf":hashlib.sha256(b"pdf").hexdigest(), "key":key}
            (root/"index.json").write_text(json.dumps({"a":row, "b":{"status":"skipped"}}))
            names = ["a.docx", "b.docx"]
            self.assertEqual(word_references(root, root, names), ["a.docx"])
            (root/"a.pdf").write_bytes(b"edited")
            with self.assertRaises(ValueError):
                word_references(root, root, names)
            (root/"a.pdf").write_bytes(b"pdf")
            (root/"a.docx").write_bytes(b"changed")
            with self.assertRaises(ValueError):
                word_references(root, root, names)

    def test_only_generated_web_hyperlinks_are_opted_in(self):
        from zipfile import ZipFile
        from word_batch import eligible
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "links.docx"
            for kind, url, expected in [
                ("hyperlink", "https://example.org", True),
                ("hyperlink", "file:///a", False),
                ("image", "https://example.org/image", False),
            ]:
                with ZipFile(path, "w") as z:
                    z.writestr("word/_rels/document.xml.rels", f'<Relationships><Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{url}" TargetMode="External"/></Relationships>')
                self.assertFalse(eligible(path))
                self.assertEqual(eligible(path, allow_links=True), expected)
