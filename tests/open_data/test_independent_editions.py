"""Offline checker guard tests. These miniature edition rows are fixtures only."""
import copy
import csv
import importlib.util
import io
import json
from pathlib import Path
import unittest

root = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("independent_twse", root / "scripts/check-twse-observations.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class IndependentEditions(unittest.TestCase):
    def setUp(self):
        self.row = dict(zip(m.API_FIELDS, ["1150313", "2330", "FIXTURE 2330", "9007199254740993", "0", "8.5", "9", "8", "8.75", "0", "123"], strict=True))
        self.selected = {"2330", "1623"}

    def wire(self, rows):
        return json.dumps(rows, ensure_ascii=False).encode()

    def csv(self, rows):
        f = io.StringIO(newline="")
        w = csv.writer(f)
        w.writerow(m.HEADER.split(","))
        for row in rows:
            w.writerow([row[k] for k in m.API_FIELDS])
        return f.getvalue().encode()

    def test_multiple_publication_dates_same_listing_credited_to_exact_resource(self):
        index = {}
        m.add_edition(index, self.wire([self.row]), m.API, self.selected)
        m.add_edition(index, self.csv([dict(self.row, Date="1150316")]), m.CSV, self.selected)
        m.add_edition(index, self.wire([dict(self.row, Date="1150317")]), m.API, self.selected)
        self.assertEqual(len(index), 3)
        self.assertIn((m.API, "2330", "2026-03-17"), index)
        self.assertNotIn((m.CSV, "2330", "2026-03-17"), index)
        self.assertEqual(index[(m.API, "2330", "2026-03-17")][1][4], 9007199254740993)

    def test_matching_repeated_edition_ok_but_conflict_or_duplicate_within_edition_fails(self):
        index = {}
        m.add_edition(index, self.wire([self.row]), m.API, self.selected)
        m.add_edition(index, self.wire([dict(self.row, ClosingPrice="8.7500")]), m.API, self.selected)
        with self.assertRaisesRegex(ValueError, "Conflicting editions"):
            m.add_edition(index, self.wire([dict(self.row, TradeVolume="9007199254740992")]), m.API, self.selected)
        with self.assertRaisesRegex(ValueError, "Duplicate listing"):
            m.add_edition({}, self.wire([self.row, self.row]), m.API, self.selected)

    def test_missing_unknown_and_zero_are_distinct(self):
        index = {}
        m.add_edition(index, self.csv([dict(self.row, TradeVolume="--")]), m.CSV, self.selected)
        m.add_edition(index, self.csv([dict(self.row, TradeVolume="")]), m.CSV, self.selected)
        with self.assertRaisesRegex(ValueError, "Conflicting editions"):
            m.add_edition(index, self.csv([dict(self.row, TradeVolume="0")]), m.CSV, self.selected)
        for text in ("NaN", "Infinity", "invalid"):
            with self.assertRaises(ValueError):
                m.number(text)

    def test_zero_matching_editions_and_unknown_sources_cannot_validate_real_asset(self):
        actual = json.loads((root / "apps/candel-site/open-data/twse-observations.json").read_bytes())
        with self.assertRaisesRegex(ValueError, "No matching edition"):
            m.verify(actual, [])
        with self.assertRaisesRegex(ValueError, "Unrecognized report resource"):
            m.add_edition({}, self.wire([self.row]), "other", self.selected)
        altered = copy.deepcopy(actual)
        altered["listings"][0]["symbol"] = "FOREIGN"
        with self.assertRaisesRegex(ValueError, "selected listing"):
            m.verify(altered, [])


if __name__ == "__main__":
    unittest.main()
