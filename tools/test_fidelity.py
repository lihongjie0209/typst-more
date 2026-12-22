import unittest
import pymupdf as pdf
from fidelity import evaluate


class FidelityTests(unittest.TestCase):
    def test_identity_and_empty_pages(self):
        with pdf.open() as doc:
            doc.new_page().insert_text((40, 80), "word word")
            doc.new_page()
            result = evaluate(doc, doc)
            self.assertEqual(result['score'], 100)
            self.assertEqual(result['pages'][0]['matched'], 2)
            self.assertFalse(result['issues'])

    def test_loss_and_new_blank_page_are_hard_failures(self):
        with pdf.open() as a, pdf.open() as b:
            a.new_page().insert_text((40, 80), "word word")
            b.new_page().insert_text((40, 80), "word")
            b.new_page()
            result = evaluate(a,b)
            self.assertIn("missing-text",result['issues'])
            self.assertIn("extra-blank",result['issues'])
            self.assertLess(result['score'],100)

    def test_moved_cell_and_font_change(self):
        with pdf.open() as a, pdf.open() as b:
            for doc, x, size in [(a,40,11),(b,90,16)]:
                page=doc.new_page()
                page.draw_rect((x,50,x+100,95))
                page.insert_text((x,80),"item",fontsize=size)
            scores=evaluate(a,b)['scores']
            for key in ['position','style','table','visual']:
                self.assertLess(scores[key],100)
