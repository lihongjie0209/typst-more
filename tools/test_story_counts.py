from io import BytesIO
import unittest
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from reverse import check_stories


class StoryCounts(unittest.TestCase):
    def test_counts_distinguish_hyphens_and_invisible_characters_in_notes(self):
        ns = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'
        body = f'<w:document {ns}><w:t>a-b\u00adc\u200b</w:t><w:footnoteReference w:id="1"/></w:document>'
        notes = f'<w:footnotes {ns}><w:footnote w:id="1"><w:t>n&#x200B;</w:t><w:softHyphen/></w:footnote></w:footnotes>'
        with ZipFile(BytesIO(), 'w') as archive:
            archive.writestr('word/document.xml', body)
            archive.writestr('word/footnotes.xml', notes)
            result = check_stories(archive, ET.fromstring(body))
        self.assertEqual(result['softHyphen'], 2)
        self.assertEqual(result['zeroWidthSpace'], 2)
