import unittest
from xml.etree import ElementTree as ET

from table_corpus import W, tables


def inspect(content):
    return tables(ET.fromstring(f'<document xmlns="{W[1:-1]}" xmlns:w="{W[1:-1]}">{content}</document>'))


class TableTests(unittest.TestCase):
    def test_omitted_and_blank_cells_are_different(self):
        omitted, _ = inspect('<tbl><tr><trPr><gridBefore w:val="1"/></trPr><tc/></tr></tbl>')
        blank, _ = inspect('<tbl><tr><tc/><tc/></tr></tbl>')
        self.assertNotEqual(omitted, blank)

    def test_nested_rows_are_scoped_and_moved_text_is_counted_once(self):
        structure, text = inspect("""<tbl><tr><sdt><sdtContent><tc>
            <moveFrom><t>old</t></moveFrom><moveTo><t>new</t></moveTo>
            <tbl><tr><tc><t>inner</t></tc></tr></tbl>
        </tc></sdtContent></sdt></tr></tbl>""")
        self.assertEqual([len(t) for t in structure], [1, 1])
        self.assertEqual(structure[0][0][-1][0][-1], 1)
        self.assertEqual(text, ["newinner", "inner"])
