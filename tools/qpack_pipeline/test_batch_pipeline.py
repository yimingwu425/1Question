"""Regression checks for selective renders, cache provenance and pack-time QA."""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from jsonschema import Draft202012Validator
from common import HERE, digest, read_json, render, write_json
from step1_scan import scan
from step2_pack import cached_pages, pack
from test_qpack_pipeline import fixtures, pdf, proposals


class BatchPipeline(unittest.TestCase):
    def test_schemas_and_rotation(self):
        schema = read_json(HERE / "question.schema.json")
        self.assertEqual(schema, read_json(HERE.parent / "schemas/question.schema.json"))
        Draft202012Validator.check_schema(schema)
        Draft202012Validator.check_schema(read_json(HERE / "manifest.schema.json"))
        from common import region
        for role in ("ms", "qp"):
            validator = Draft202012Validator(schema["properties"][role + "_regions"]["items"])
            page = dict(page=1, page_width=300, page_height=400, rotation=90)
            r = region(page, [1, 2, 3, 4])
            self.assertEqual(r["page_rotation"], 90)
            validator.validate(r)
            self.assertFalse(validator.is_valid(dict(r, page_rotation=45)))
            self.assertNotIn("page_rotation", region(dict(page, rotation=0), r["bbox"]))

    def test_flagged_and_none_remove_stale_renders(self):
        pages = [dict(page=n, rotation=rot, lines=[dict(text=text)])
                 for n, (rot, text) in enumerate([(0, "clean"), (90, "rotated"), (0, ""), (0, "�")], 1)]
        with tempfile.TemporaryDirectory() as tmp, patch("common.cli") as cli:
            dest = Path(tmp)
            (dest / "001.png").touch()
            render(Path("test.pdf"), pages, dest, "flagged")
            self.assertFalse((dest / "001.png").exists())
            self.assertEqual([call.args[3] for call in cli.call_args_list], [2, 3, 4])
            cli.reset_mock()
            render(Path("test.pdf"), pages, dest, "none")
            cli.assert_not_called()

    def test_cache_fallback(self):
        with tempfile.TemporaryDirectory() as tmp, patch("step2_pack.extract", return_value=["fresh"]) as extract:
            work = Path(tmp)
            path = work / "source.pdf"
            cache = work / "evidence/source.json"
            for doc in (None, ["legacy"], {"source_sha256": "other", "pages": [1]}):
                if doc is not None:
                    write_json(cache, doc)
                self.assertEqual(cached_pages(work, path, "wanted", digest(cache.read_bytes()) if doc else None), ["fresh"])
            write_json(cache, {"source_sha256": "wanted", "pages": [2]})
            self.assertEqual(cached_pages(work, path, "wanted", "wrong"), ["fresh"])
            self.assertEqual(cached_pages(work, path, "wanted", digest(cache.read_bytes())), [2])
            self.assertEqual(extract.call_count, 4)

    def test_custom_scan_pack_qa(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src, work = root / "src", root / "work"
            qp, ms = fixtures(src)
            pdf(ms, [[(750, "Physics 9702/22"), (722, "May/June 2024"), (690, "Mark Scheme")],
                     [(720, "1 Two volts across resistor.")]])
            for path in (qp, ms):
                path.rename(path.with_name(path.name.replace("_", "-")))
            manifest = root / "manifest.json"
            write_json(manifest, {"filenameRegex": r"^(9702)-([msw])(\d{2})-(ms|qp)-(\d{2})\.pdf$"})
            scan(src, work, render_pages="none", pack_manifest=manifest)
            self.assertFalse(list(work.rglob("*.png")))
            self.assertEqual({p.name for p in (work / "sources").iterdir()}, {p.name for p in src.iterdir()})
            path = work / "9702_s24_22"
            draft = read_json(path / "candidates_draft.json")
            rows = proposals(work)
            row = rows[0]
            row["quality"]["status"] = "needs_review"
            row["stem_text"] += " extraneous"
            write_json(path / "proposal.json", [row])
            out = root / "qa.1qpack"
            with patch("step2_pack.extract", side_effect=AssertionError("cache miss")), redirect_stdout(StringIO()) as log:
                pack(work, out, None, "test", "embedded", None)
            self.assertIn("questions=1 unclassified=0 needs_review=1 low_overlap_warnings=1 missing_companion_pages=1", log.getvalue())
            with ZipFile(out) as z:
                question = json.loads(z.read("questions.jsonl"))
            chapter = row["syllabus_tags"][0]["syllabus_ref"].split(".")[0]
            self.assertEqual(question["topics"], [draft["topic_chapters"][chapter]])
