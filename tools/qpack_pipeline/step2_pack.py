#!/usr/bin/env python3
"""Validate verified proposals against original PDFs, then atomically publish a v1 ZIP."""
import argparse
from datetime import datetime, timezone
import json
import math
import os
from pathlib import Path
import re
import sys
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile

from jsonschema import Draft202012Validator
from common import BUNDLED_PACKS, HERE, candidates, check_cover, digest, extract, filename_pattern, identify, mcq_key, read_json, region_text, tokens

MAX_ARCHIVE = 96 * 1024 * 1024
MAX_EXPANDED = 240 * 1024 * 1024
QUESTION = Draft202012Validator(read_json(HERE / "question.schema.json"))
MANIFEST = Draft202012Validator(read_json(HERE / "manifest.schema.json"))
IDENTITY = ("paper_type", "year", "season", "component", "variant")


def check_schema(validator, data):
    error = next(validator.iter_errors(data), None)
    if error:
        field = ".".join(map(str, error.absolute_path)) or "$"
        raise ValueError(f"{field}: {error.message[:300]}")


def require(ok, field, message):
    if not ok:
        raise ValueError(f"{field}: {message}")


def regions(q, role, pages):
    areas = q[f"{role}_regions"]
    declared = q[f"{role}_pages"]
    unique = sorted({r["page"] for r in areas})
    require(declared == unique and [r["page"] for r in areas] == sorted(r["page"] for r in areas),
            f"{role}_pages", "页码必须升序去重并与区域保持一致")
    for i, r in enumerate(areas):
        label = f"{role}_regions[{i}]"
        require(r["page"] <= len(pages), label + ".page", "超出 PDF 页数")
        p = pages[r["page"] - 1]
        w, h = p["page_width"], p["page_height"]
        require(abs(r["page_width"] - w) <= 0.1 and abs(r["page_height"] - h) <= 0.1,
                label, "尺寸与原 PDF 不符")
        require("page_rotation" not in r or r["page_rotation"] == p["rotation"],
                label + ".page_rotation", "旋转角度与原 PDF 不符")
        x0, y0, x1, y1 = r["bbox"]
        require(0 <= x0 < x1 <= w and 0 <= y0 < y1 <= h, label + ".bbox", "坐标为空或越界")
    return region_text(pages, areas)


def validate(q, exam, subject, roles, sources, evidence, syllabus, is_mcq, official, seen):
    check_schema(QUESTION, q)
    n = q["question_no"]
    require(q["id"] == f"{exam}::q{n}" and q["id"] not in seen and n == q["top_no"],
            "id", "题号、ID 或 top_no 不一致，或 ID 重复")
    require(q["subject"] == subject, "subject", "与学科不一致")
    qp, ms = [sources[roles[r]] for r in ("qp", "ms")]
    require(q["source"] == Path(qp["filename"]).stem, "source", "必须是 QP 文件名（去扩展名）")
    for field in IDENTITY:
        require(q[field] == qp[field], field, "与原卷标识不一致")
    require(q["qp_file_id"] == qp["file_id"] and q["ms_file_id"] == ms["file_id"],
            "qp_file_id/ms_file_id", "必须对应同一考卷正版 QP/MS")
    parts = q["subparts"]
    require(sum(x["marks"] for x in parts) == q["marks"], "subparts", "小问分值之和必须等于 marks")
    refs = [x["ref"] for x in parts]
    require(len(set(refs)) == len(refs)
            and all(re.fullmatch(re.escape(n) + r"(?:\([a-z0-9]+\))*", ref) for ref in refs),
            "subparts.ref", "小问指向的题号不正确或重复")
    tags = q["syllabus_tags"]
    require(sum(t["tag_role"] == "primary" for t in tags) == 1, "syllabus_tags", "必须有一个 primary")
    require(len({t["tag_id"] for t in tags}) == len(tags), "syllabus_tags", "tag_id 重复")
    require(math.isclose(sum(t["weighted_marks_for_tag"] for t in tags), q["marks"], abs_tol=1e-6),
            "syllabus_tags.weighted_marks_for_tag", "权重总和不等于 marks")
    for t in tags:
        point = syllabus.get(t["tag_id"])
        require(point and point["syllabusRef"] == t["syllabus_ref"], "syllabus_tags.tag_id",
                f"考纲中没有此 ID / ref 对：{t['tag_id']} / {t['syllabus_ref']}")
    qp_pages, ms_pages = evidence[qp["filename"]], evidence[ms["filename"]]
    stem, answer = regions(q, "qp", qp_pages), regions(q, "ms", ms_pages)
    shared = q["layout_hints"]["shared_stimulus_pages"]
    require(shared == sorted(set(shared)) and all(p <= len(qp_pages) for p in shared),
            "layout_hints.shared_stimulus_pages", "共用材料页码重复或超出原卷范围")

    warnings = 0

    def overlap(proposed, found, field):
        nonlocal warnings
        expected, real = tokens(proposed), tokens(found)
        rate = len(expected & real) / max(1, len(expected))
        require(rate >= 0.70 and bool(real), field,
                f"所选 PDF 区域与文本关键词重合度 {rate:.0%}，至少需要 70%")
        warnings += int(rate < 0.85)
    overlap(q["stem_text"], stem, "stem_text/qp_regions")
    if is_mcq:
        expected = official.get(int(n), {}).get("answer")
        require(expected and q["mcq_answer"] == expected and q["marks"] == 1,
                "mcq_answer", "与官方答案表或单题分值不符")
        require(re.search(rf"(?<![\w/]){n}\s+{expected}(?![\w/])", answer),
                "ms_regions", "裁切框未覆盖官方答案行")
        require(re.search(rf"(?<![A-Za-z]){expected}(?![A-Za-z])", q["answer_text"]),
                "answer_text", "未包含官方答案选项")
    else:
        require(q["mcq_answer"] is None, "mcq_answer", "主观题应为 null")
        overlap(q["answer_text"], answer, "answer_text/ms_regions")
    seen.add(q["id"])
    return warnings


def cached_pages(work, path, source_hash, cache_hash):
    cache = work / "evidence" / (path.stem + ".json")
    if cache_hash and cache.is_file():
        raw = cache.read_bytes()
        if digest(raw) == cache_hash:
            doc = json.loads(raw)
            if isinstance(doc, dict) and doc.get("source_sha256") == source_hash and doc.get("pages"):
                return doc["pages"]
    # Older workspaces have only bare page arrays, with no PDF binding.
    return extract(path)


def chapter_topics(tags, chapters):
    names = (chapters.get(tag["syllabus_ref"].split(".", 1)[0]) for tag in tags)
    return list(dict.fromkeys(name for name in names if name))


def pack(work, out, pack_id, model, mode, subject_pack):
    work, out = work.resolve(strict=True), out.resolve()
    require(out.suffix == ".1qpack", "output", "文件扩展名必须是 .1qpack")
    inventory = read_json(work / "inventory.json")
    subject = inventory["subject"]
    optional = subject_pack.resolve(strict=True) if subject_pack else None
    reference = optional or BUNDLED_PACKS / subject
    profile = read_json(reference / "manifest.json")
    syllabus_bytes = (reference / "syllabus.json").read_bytes()
    require(profile["id"] == subject, "subject_pack.manifest.id", "与原卷学科不一致")
    syllabus = json.loads(syllabus_bytes)
    archived_meta = {}
    if optional:
        archived_meta = {f"subject_pack/{name}": (optional / name).read_bytes()
                         for name in ("manifest.json", "syllabus.json", "composer_rules.json")}
        pdf = optional / "syllabus.pdf"
        if pdf.is_file():
            archived_meta["subject_pack/syllabus.pdf"] = pdf.read_bytes()
            require(digest(archived_meta["subject_pack/syllabus.pdf"]) == syllabus.get("sourceSha256"),
                    "subject_pack.syllabus.pdf", "哈希与 syllabus.json 不一致")
    sources, evidence, embedded = {}, {}, {}
    pattern = filename_pattern(inventory if "filenameRegex" in inventory else profile)
    found_ids = set()
    for s in inventory["sources"]:
        name = s["filename"]
        parsed = identify(name, pattern)
        require(parsed and name not in sources and s["file_id"] not in found_ids
                and parsed.pop("subject") == subject
                and all(s[k] == x for k, x in parsed.items()), "sources", f"无效或重复来源：{name}")
        path = work / "sources" / name
        data = path.read_bytes()
        require(0 < len(data) <= 25 * 1024 * 1024 and digest(data) == s["sha256"],
                "sources.sha256", f"原件已变化：{name}")
        if mode == "embedded":
            embedded[f"sources/{name}"] = data
        evidence[name] = cached_pages(work, path, s["sha256"], inventory.get("evidence_sha256", {}).get(name))
        check_cover(path, {**s, "subject": subject}, evidence[name])
        require(len(evidence[name]) == s["pages"], "sources.pages", f"原件页数已变化：{name}")
        sources[name] = s
        found_ids.add(s["file_id"])
    rows, seen = [], set()
    overlap_warnings = missing_companion_pages = 0
    for exam, roles in sorted(inventory["groups"].items()):
        qp, ms = sources[roles["qp"]], sources[roles["ms"]]
        require(qp["exam_code"] == ms["exam_code"] == exam and qp["role"] == "qp" and ms["role"] == "ms",
                "sources", f"QP/MS 未正确配对：{exam}")
        rule = profile["papers"][qp["paper_type"]]
        is_mcq = rule["formatType"] == "mcq_omr"
        proposal = read_json(work / exam / "proposal.json")
        require(isinstance(proposal, list) and proposal, f"{exam}.proposal", "需要非空题目对象数组")
        official = mcq_key(evidence[ms["filename"]]) if is_mcq else {}
        for q in proposal:
            n = q.get("question_no", "?") if isinstance(q, dict) else "?"
            try:
                overlap_warnings += validate(q, exam, subject, roles, sources, evidence, syllabus["points"], is_mcq, official, seen)
            except (ValueError, KeyError, TypeError) as e:
                raise ValueError(f"{exam} Q{n} {e}") from e
            if syllabus.get("chapters"):
                q["topics"] = chapter_topics(q["syllabus_tags"], syllabus["chapters"])
                check_schema(QUESTION, q)
            rows.append(q)
        # A verified proposal can repair a missed MS anchor. Report remaining
        # distinct QP pages whose candidate lacks a corresponding answer.
        paired = set(official if is_mcq else candidates(evidence[ms["filename"]], "ms"))
        paired.update(int(q["question_no"]) for q in proposal)
        missing_companion_pages += len({r["page"] for n, rr in candidates(evidence[qp["filename"]], "qp").items()
                                        if n not in paired for r in rr})
    rows.sort(key=lambda q: (q["id"].split("::")[0], int(q["question_no"])))
    questions = "".join(json.dumps(q, ensure_ascii=False, separators=(",", ":"), allow_nan=False) + "\n"
                        for q in rows).encode("utf-8")
    manifest = dict(format="1qpack", schema_version=1,
                    pack_id=pack_id or f"{subject}-{digest(questions)[:12]}",
                    created_at=datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z"),
                    producer=dict(tool="1question-ingest-cli", model=model), board="CAIE", subject=subject,
                    source_mode=mode, sources=list(sources.values()), question_count=len(rows),
                    sha256_questions_jsonl=digest(questions))
    check_schema(MANIFEST, manifest)
    out.parent.mkdir(parents=True, exist_ok=True)
    files = {"pack_manifest.json": json.dumps(manifest, ensure_ascii=False, indent=2).encode("utf-8"),
             "questions.jsonl": questions, **archived_meta, **embedded}
    require(sum(map(len, files.values())) <= MAX_EXPANDED, "archive", "解包内容超过 240 MiB，请分批")
    fd, staging = tempfile.mkstemp(prefix="." + out.name + "-", dir=out.parent)
    os.close(fd)
    try:
        with ZipFile(staging, "w", ZIP_DEFLATED, compresslevel=4, allowZip64=False) as z:
            for name, data in files.items():
                z.writestr(name, data)
        require(Path(staging).stat().st_size <= MAX_ARCHIVE, "archive", "数据包超过 96 MiB，请分批")
        os.replace(staging, out)
    finally:
        Path(staging).unlink(missing_ok=True)
    print(f"QA: questions={len(rows)} unclassified={sum(not q['topics'] for q in rows)} "
          f"needs_review={sum(q['quality']['status'] == 'needs_review' for q in rows)} "
          f"low_overlap_warnings={overlap_warnings} missing_companion_pages={missing_companion_pages}")
    print(f"PASS pack: {manifest['pack_id']}; {len(rows)} questions; {mode}; {out}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--pack-id")
    parser.add_argument("--model", default="external-ai-version-not-specified")
    parser.add_argument("--source-mode", choices=("embedded", "external_ref"), default="embedded")
    parser.add_argument("--subject-pack", type=Path)
    args = parser.parse_args()
    try:
        pack(args.work, args.out, args.pack_id, args.model, args.source_mode, args.subject_pack)
    except (ValueError, KeyError, OSError, TypeError, RuntimeError) as e:
        sys.exit(f"ERROR pack: {e}")
