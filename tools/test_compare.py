import unittest
from compare import match_words


class RepeatTests(unittest.TestCase):
    def test_reordered_cells_are_matched_once(self):
        a = {'x': [(0, 0), (0, 20), (80, 0)]}
        b = {'x': [(80, 1), (0, 21), (0, 1)]}
        pairs = match_words(a, b)
        self.assertEqual(len(pairs), 3)
        self.assertTrue(all(abs(x[1]-y[1]) == 1 and x[0] == y[0] for _, x, y in pairs))

    def test_missing_copy_does_not_shift_later_rows(self):
        a = {'x': [(0, 0), (0, 30), (0, 60)]}
        b = {'x': [(0, 0), (0, 61)]}
        pairs = match_words(a, b)
        self.assertEqual({x for _, x, _ in pairs}, {(0, 0), (0, 60)})
        self.assertEqual(len(pairs), 2)
