import unittest
from xml.etree import ElementTree as ET

from math_corpus import M, signature


def tree(content):
    return signature(ET.fromstring(f'<oMath xmlns="{M[1:-1]}" xmlns:m="{M[1:-1]}">{content}</oMath>'))


class FormulaTests(unittest.TestCase):
    def test_word_can_split_runs_but_not_change_the_operand(self):
        self.assertEqual(tree("<r><t>ab</t></r>"), tree("<r><t>a</t></r><r><t>b</t></r>"))
        self.assertNotEqual(tree("<nary><e><r><t>ab</t></r></e></nary>"),
                            tree("<nary><e><r><t>a</t></r></e></nary><r><t>b</t></r>"))

    def test_binomial_stack_is_not_a_fraction_with_a_rule(self):
        self.assertNotEqual(tree('<f><fPr><type m:val="noBar"/></fPr><num/><den/></f>'),
                            tree("<f><num/><den/></f>"))

    def test_identical_arguments_cannot_mask_a_different_operator(self):
        self.assertNotEqual(tree('<nary><naryPr><chr m:val="∑"/></naryPr></nary>'),
                            tree('<nary><naryPr><chr m:val="∏"/></naryPr></nary>'))
