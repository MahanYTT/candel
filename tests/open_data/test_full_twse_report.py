"""Synthetic data below is used only to validate the format; no example values ship in the app."""
import copy
import csv
import importlib.util
import io
from pathlib import Path
import unittest

root = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("board_tool", root / "scripts/update-twse-board.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class FullReport(unittest.TestCase):
    def setUp(self):
        self.rows = [["1150315", "00A", "Fixture, one", "9007199254740993", "", "2.00", "3", "1.25", "2.50", "", "212"],
                     ["1150315", "QD-1", "Fixture two", "0", "0", "", "", "", "--", "", "0"]]
        self.at = "2026-03-16T00:00:00Z"

    def file(self, rows, header=None):
        stream = io.StringIO(newline="")
        w = csv.writer(stream)
        w.writerow(m.HEADER if header is None else header)
        w.writerows(rows)
        return stream.getvalue().encode("utf-8-sig")

    def test_all_rows_original_code_spelling_nonrounded_precision_and_missing_versus_zero(self):
        doc = m.from_csv(self.file(self.rows), self.at)
        self.assertEqual((doc["row_count"], doc["reported_closes"], doc["session_date"]), (2,1,"2026-03-15"))
        self.assertEqual(doc["rows"][0], ["00A", "Fixture, one", "2.00","3","1.25","2.50","9007199254740993","212"])
        self.assertEqual(doc["rows"][1], ["QD-1", "Fixture two", None,None,None,None,"0","0"])
        self.assertFalse(any(k in doc["fields"] for k in ("currency","mic_code","instrument_type","live","tradeable")))

    def test_mixed_dates_duplicate_rows_malformed_header_or_contradictory_economics_fail_whole_edition(self):
        for index, value in [(0,"1150314"), (1,"00A"), (3,"-5"), (10,"bad"), (7,"7.00"), (8,"2.000000000")]:
            rows = copy.deepcopy(self.rows)
            if index == 7:
                rows[1][8] = "2"
            rows[1][index] = value
            with self.subTest(index=index), self.assertRaises(ValueError):
                m.from_csv(self.file(rows), self.at)
        with self.assertRaisesRegex(ValueError, "header"):
            m.from_csv(self.file([], m.HEADER[:-1]), self.at)
        with self.assertRaises(ValueError):
            m.from_csv(self.file(self.rows), "2026-03-14T01:00:00Z")

    def test_stale_same_date_disagreement_and_disappearing_universe_never_mutate_input(self):
        saved=m.from_csv(self.file(self.rows),self.at)
        self.assertFalse(m.admit(saved, copy.deepcopy(saved)))
        for key,val in [("session_date","2026-03-14"),("rows",[])]:
            x=copy.deepcopy(saved);x[key]=val
            with self.assertRaises(ValueError):
                m.admit(saved,x)
        x=copy.deepcopy(saved);x.update(session_date="2026-03-16",row_count=1)
        with self.assertRaisesRegex(ValueError, "disappeared"):
            m.admit(saved,x)

    def test_corrupt_count_or_credit_rejected_even_without_live_sources(self):
        doc=m.from_csv(self.file(self.rows),self.at)
        for key,val in [("row_count",True),("reported_closes",2),("attribution",""),("source_sha256","x"),("license_url","https://example.invalid"),("fields",["open"])]:
            with self.subTest(key=key),self.assertRaises(ValueError):
                m.validate(dict(doc, **{key:val}))


if __name__ == "__main__":
    unittest.main()
