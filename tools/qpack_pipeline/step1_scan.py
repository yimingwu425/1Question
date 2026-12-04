#!/usr/bin/env python3
"""Extract local PDFs into inspectable drafts; no network or model calls."""
import argparse
import shutil
import sys
from pathlib import Path

from common import BUNDLED_PACKS, candidates, check_cover, digest, extract, filename_pattern, identify, mcq_key, read_json, region_text, render, write_json


def scan(directory, output, subject_pack=None, render_pages="all", pack_manifest=None):
    directory, output = directory.resolve(strict=True), output.resolve()
    if not directory.is_dir() or directory == output or output in directory.parents:
        raise ValueError("输入必须是原件目录，工作目录不得与原件目录相同或位于其上级")
    manifest_path = pack_manifest or (subject_pack / "manifest.json" if subject_pack else None)
    pattern = filename_pattern(read_json(manifest_path)) if manifest_path else None
    bundled_patterns = [] if pattern else [
        (manifest.parent.name, filename_pattern(read_json(manifest)))
        for manifest in sorted(BUNDLED_PACKS.glob("*/manifest.json"))
    ]
    files, subjects = {}, set()
    for path in sorted(directory.rglob("*")):
        if path.is_symlink() or not path.is_file() or output in path.parents:
            continue
        if pattern is not None:
            source = identify(path.name, pattern)
        else:
            source = next((item for sid, rule in bundled_patterns
                           if (item := identify(path.name, rule)) and item["subject"] == sid), None)
        if source is None:
            continue
        subjects.add(source["subject"])
        name = source["filename"]
        if name in files:
            raise ValueError(f"{name}: 多份同名原件，请先消除歧义")
        files[name] = path, source
    if len(subjects) != 1:
        raise ValueError("一个 .1qpack 只含一个学科；请为各学科指定独立输入目录")
    subject = subjects.pop()
    pack = subject_pack.resolve(strict=True) if subject_pack else BUNDLED_PACKS / subject
    profile = read_json(pack / "manifest.json")
    if profile["id"] != subject:
        raise ValueError("学科包和 PDF 科目不匹配")
    chapters = read_json(pack / "syllabus.json").get("chapters", {})
    groups, supplements = {}, {}
    for name, (_, source) in files.items():
        group = groups if source["variant"] else supplements
        roles = group.setdefault(source["exam_code"], {})
        if source["role"] in roles:
            raise ValueError(f"{name}: 同一考卷存在多份 {source['role']}")
        roles[source["role"]] = name
    if not groups:
        raise ValueError("未找到 QP/MS 原卷")
    for exam, roles in groups.items():
        if not {"qp", "ms"} <= roles.keys():
            raise ValueError(f"{exam}: 缺少对应 QP 或 MS")
        roles.update(supplements.get(exam.rsplit("_", 1)[0], {}))
    output.mkdir(parents=True, exist_ok=True)
    (output / "inventory.json").unlink(missing_ok=True)
    evidence, evidence_hashes = {}, {}
    for name, (original, source) in files.items():
        if not 0 < original.stat().st_size <= 25 * 1024 * 1024:
            raise ValueError(f"{name}: 原件超过 25 MiB 或为空")
        data = original.read_bytes()
        if not data.startswith(b"%PDF-"):
            raise ValueError(f"{name}: 文件不是 PDF")
        checksum = digest(data)
        source.update(file_id="src-" + checksum[:32], sha256=checksum)
        local = output / "sources" / name
        local.parent.mkdir(exist_ok=True)
        local.write_bytes(data)
        pages = extract(local)
        check_cover(local, source, pages)
        render(local, pages, output / "pages" / local.stem, render_pages)
        source["pages"] = len(pages)
        evidence[name] = pages
        cache = output / "evidence" / f"{local.stem}.json"
        write_json(cache, dict(source_sha256=checksum, pages=pages))
        evidence_hashes[name] = digest(cache.read_bytes())
    for exam, roles in groups.items():
        qp, ms = evidence[roles["qp"]], evidence[roles["ms"]]
        paper = files[roles["qp"]][1]["paper_type"]
        rule = profile.get("papers", {}).get(paper)
        if not rule:
            raise ValueError(f"{exam}: 对应学科包没有 {paper} 规则")
        qps, mss = candidates(qp, "qp"), candidates(ms, "ms")
        is_mcq = rule["formatType"] == "mcq_omr"
        answers = mcq_key(ms) if is_mcq else {}
        if is_mcq:
            write_json(output / exam / "mcq_draft.json", answers)
        rows = []
        for n, qr in qps.items():
            ar = answers.get(n, {}).get("regions", []) if is_mcq else mss.get(n, [])
            rows.append(dict(question_no=str(n), topics=[], qp_regions=qr, ms_regions=ar,
                             stem_text=region_text(qp, qr), answer_text=region_text(ms, ar),
                             mcq_answer=answers.get(n, {}).get("answer")))
        write_json(output / exam / "candidates_draft.json", dict(
            exam_code=exam, format=rule["formatType"], source_files=roles,
            qp_file_id=files[roles["qp"]][1]["file_id"],
            ms_file_id=files[roles["ms"]][1]["file_id"],
            topic_chapters=chapters, candidate_count=len(rows), candidates=rows))
    shutil.copyfile(pack / "syllabus.json", output / "syllabus.json")
    write_json(output / "inventory.json", dict(
        subject=subject, groups=groups, filenameRegex=(pattern or filename_pattern(profile)).pattern,
        evidence_sha256=evidence_hashes, sources=[
            {k: v for k, v in source.items() if k != "subject"} for _, source in files.values()]))
    print(f"PASS scan: {subject}; {len(groups)} pairs; {len(evidence)} PDFs")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pdf_dir", type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--subject-pack", type=Path, help="学科包目录（默认随软件内置学科包）")
    parser.add_argument("--pack-manifest", type=Path, help="覆盖文件名识别规则的 manifest.json")
    parser.add_argument("--render-pages", choices=("all", "flagged", "none"), default="all")
    args = parser.parse_args()
    try:
        scan(args.pdf_dir, args.out, args.subject_pack, args.render_pages, args.pack_manifest)
    except (ValueError, OSError, KeyError, RuntimeError) as e:
        sys.exit(f"ERROR scan: {e}")
