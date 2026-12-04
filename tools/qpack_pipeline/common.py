"""Shared deterministic primitives for the offline CAIE pack producer."""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BUNDLED_PACKS = HERE.parents[1] / "server" / "assets" / "packs"
NAME = re.compile(r"(?i)^(\d{4})_([msw])(\d{2})_(?:(qp|ms)_(\d{2})|(gt|er))\.pdf$")
FOOTER = ("©", "Permission to reproduce", "BLANK PAGE", "Copyright Acknowledgements")


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def read_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def write_json(path: Path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def filename_pattern(profile):
    value = profile.get("filenameRegex")
    if value is None:
        return NAME
    try:
        pattern = re.compile(value)
    except (re.error, TypeError) as exc:
        raise ValueError(f"filenameRegex: {exc}") from exc
    if pattern.groups not in (5, 6):
        raise ValueError("filenameRegex: expected captures subject, season, year, role, variant[, supplement]")
    return pattern


def identify(name: str, pattern=NAME):
    if (not name.lower().endswith(".pdf") or name.startswith(".") or len(name) > 255
            or any(c in "/\\:" or ord(c) < 32 or ord(c) == 127 for c in name)):
        return None
    match = pattern.fullmatch(name)
    if match is None and pattern is not NAME:
        # Subject manifests normally describe QP/MS only; keep standard GT/ER.
        standard = NAME.fullmatch(name)
        if standard and standard[6]:
            match = standard
    if match is None:
        return None
    subject, season, yy, role, variant, *extra = match.groups()
    supplement = extra[0] if extra else None
    role = (role or supplement or "").lower()
    if not (re.fullmatch(r"[0-9]{4}", subject or "") and
            re.fullmatch(r"[msw]", (season or "").lower()) and re.fullmatch(r"[0-9]{2}", yy or "") and
            ((role in ("qp", "ms") and re.fullmatch(r"[0-9]{2}", variant or "")) or
             (role in ("gt", "er") and not variant))):
        raise ValueError(f"filenameRegex: invalid CAIE identity in {name}")
    season = season.lower()
    return dict(
        subject=subject,
        filename=name.lower() if NAME.fullmatch(name) and pattern.fullmatch(name.lower()) else name,
        role=role,
        exam_code=f"{subject}_{season}{yy}" + (f"_{variant}" if variant else ""),
        paper_type=f"paper{variant[0]}" if variant else "",
        year=2000 + int(yy),
        season=season,
        component=variant[0] if variant else "",
        variant=variant or "",
    )


def cli(*args: str) -> str:
    executable = os.environ.get("STUDY_PDFCRAFT_BIN") or shutil.which("pdfcraft-cli")
    if not executable:
        raise ValueError("设置 STUDY_PDFCRAFT_BIN 或将 PdfCraft CLI 0.20.0 放入 PATH")
    done = subprocess.run([executable, *map(str, args)], capture_output=True, text=True, timeout=90)
    if done.returncode:
        raise ValueError(f"PdfCraft 退出 {done.returncode}：{done.stderr[-1200:]}")
    return done.stdout


def report(steps: list[dict]) -> list:
    with tempfile.TemporaryDirectory(prefix="1qpack-pdfcraft-") as temporary:
        path = Path(temporary, "pipeline.json")
        write_json(path, steps)
        data = json.loads(cli("run", "--script", path, "--report"))
    if not data.get("ok") or any(step.get("status") != "ok" for step in data["steps"]):
        raise ValueError(f"PdfCraft pipeline 失败：{str(data)[:1000]}")
    return [step["result"] for step in data["steps"]]


def step(tool, **args):
    return {"tool": tool, "args": args}


def extract(path: Path) -> list[dict]:
    opened = step("doc_open", path=str(path))
    meta = report([opened, step("doc_info", doc=1)])[1][0]["pages"]
    if not 1 <= len(meta) <= 500:
        raise ValueError(f"{path.name}: 页数必须为 1–500")
    pages = []
    for start in range(0, len(meta), 20):
        chunk = list(enumerate(meta[start:start + 20], start + 1))
        rotations = [step("page_rotate", doc=1, pages=[n], degrees=-p["rotation"])
                     for n, p in chunk if p.get("rotation")]
        output = report([opened, *rotations, *(step("text_lines", doc=1, page=n) for n, _ in chunk)])
        for (n, p), result in zip(chunk, output[1 + len(rotations):], strict=True):
            width, height = p["width"], p["height"]
            if p.get("rotation", 0) % 180:
                width, height = height, width
            pages.append(dict(page=n, page_width=width, page_height=height,
                              rotation=p.get("rotation", 0) % 360,
                              **({"page_rotation": p["rotation"] % 360} if p.get("rotation", 0) % 360 else {}),
                              lines=result[0]["lines"]))
    return pages


def render(path: Path, pages: list[dict], dest: Path, mode="all"):
    if mode not in ("all", "flagged", "none"):
        raise ValueError(f"Unknown render mode: {mode}")
    if mode == "none":
        pages = []
    elif mode == "flagged":
        def flagged(page):
            text = " ".join(line["text"] for line in page["lines"]).strip()
            return page["rotation"] or not text or "�" in text
        pages = [p for p in pages if flagged(p)]
    # Remove generated PNGs left by a more permissive previous scan.
    wanted = {f"{p['page']:03}.png" for p in pages}
    for old in dest.glob("[0-9][0-9][0-9].png"):
        if old.name not in wanted:
            old.unlink()
    if pages:
        dest.mkdir(parents=True, exist_ok=True)
    for p in pages:
        cli("render", path, "--page", p["page"], "--dpi", "150", "--out", dest / f"{p['page']:03}.png")


def check_cover(path, source, pages):
    cover = " ".join(l["text"] for l in pages[0]["lines"])
    subject, year, variant = source["subject"], source["year"], source["variant"]
    ref = subject + (rf"\s*/\s*{variant}(?!\d)" if variant else r"(?!\d)")
    if not re.search(r"(?<!\d)" + ref, cover) or not re.search(rf"\b{year}\b", cover):
        raise ValueError(f"{path.name}: 首页 identity 缺少可核对的科目、卷别或年份")
    seasons = {"s": r"May\s*/\s*June|May.{0,3}June|\bJune\b", "w": r"Oct(?:ober)?\s*/\s*Nov(?:ember)?|\bNovember\b", "m": r"Feb(?:ruary)?\s*/\s*Mar(?:ch)?|\bMarch\b"}
    if not re.search(seasons[source["season"]], cover, re.I):
        raise ValueError(f"{path.name}: 首页 season 与文件名不匹配")
    if source["role"] == "ms" and not re.search(r"mark\s+scheme", cover, re.I):
        raise ValueError(f"{path.name}: 首页 role 缺少 Mark Scheme")
    if source["role"] == "qp" and re.search(r"mark\s+scheme", cover, re.I):
        raise ValueError(f"{path.name}: QP 文件首页为 Mark Scheme")


def tokens(s):
    return set(re.findall(r"[a-z0-9]{2,}", s.lower()))


def region(page, bbox):
    return dict(page=page["page"], bbox=[round(x, 3) for x in bbox],
                page_width=page["page_width"], page_height=page["page_height"],
                **({"page_rotation": page["rotation"]} if page.get("rotation") else {}))


def orient_rect(bbox, w, h, rotation):
    """PdfCraft's unrotated top-left coordinates -> PDF display coordinates."""
    x0, y0, x1, y1 = bbox
    return {
        0: [x0, y0, x1, y1],
        90: [h-y1, x0, h-y0, x1],
        180: [w-x1, h-y1, w-x0, h-y0],
        270: [y0, w-x1, y1, w-x0],
    }[rotation % 360]


def display_pages(pages):
    for raw in pages:
        w, h, rotation = raw["page_width"], raw["page_height"], raw["rotation"]
        if not rotation:
            yield raw
            continue
        if rotation % 180:
            dw, dh = h, w
        else:
            dw, dh = w, h
        yield {**raw, "page_width":dw, "page_height":dh,
               "lines":[{**l, "rect": orient_rect(l["rect"],w,h,rotation)} for l in raw["lines"]]}


def stored_region(pages, display_page, bbox):
    raw = pages[display_page["page"] - 1]
    return region(raw,orient_rect(bbox,display_page["page_width"],display_page["page_height"],-raw["rotation"]))


def usable_top(page, role):
    if role != "ms":
        return 48.0
    header = [l["rect"][3] + 1 for l in page["lines"]
              if l["text"].strip() in {"Question", "Answer", "Marks"} and l["rect"][1] < 110]
    return max([48.0, *header])


def usable_bottom(page):
    candidates = [l["rect"][1] - 8 for l in page["lines"]
                  if l["text"].strip().startswith(FOOTER) and l["rect"][1] > 100]
    return min([page["page_height"] - 45, *candidates])


def region_text(pages, regions):
    out = []
    for r in regions:
        x0, y0, x1, y1 = r["bbox"]
        out.extend(l["text"] for l in pages[r["page"] - 1]["lines"]
                   if (x0 - 0.25 <= l["rect"][0] and y0 - 0.25 <= l["rect"][1]
                       and x1 + 0.25 >= l["rect"][2] and y1 + 0.25 >= l["rect"][3]))
    return "\n".join(out)


def structured_table(page):
    return {"Question", "Answer", "Marks"} <= {l["text"].strip() for l in page["lines"]
                                               if l["rect"][1] < 130}


def anchors(pages, role):
    pattern = re.compile(r"^([1-9]\d?)((?:\([a-z0-9]+\))*)\.?($|\s+\S.*)")
    require_table = role == "ms" and any(structured_table(p) for p in pages[1:])
    for p in pages[1:]:
        if require_table and not structured_table(p):
            continue
        bottom = usable_bottom(p)
        for l in sorted(p["lines"], key=lambda l: (l["rect"][1], l["rect"][0])):
            x, y, *_ = l["rect"]
            match = pattern.match(l["text"].strip())
            if not match or not (30 <= x <= (110 if role == "ms" else 85) and 45 < y < bottom):
                continue
            if role == "qp" and match[2]:
                continue
            yield int(match[1]), p["page"], l["rect"]


def candidates(pages, role):
    # Retain only increasing top-level anchors; repeated MS subpart anchors belong to the same question.
    displayed = list(display_pages(pages))
    starts = []
    for n, page, rect in anchors(displayed, role):
        if not starts or n > starts[-1][0]:
            starts.append((n, page, rect))
    result = {}
    for index, (n, start, rect) in enumerate(starts):
        next_item = starts[index + 1] if index + 1 < len(starts) else None
        end = next_item[1] if next_item else len(pages)
        regions = []
        for p in displayed[start - 1:end]:
            if any(l["text"].strip() == "BLANK PAGE" for l in p["lines"]):
                continue
            y0 = max(usable_top(p, role), rect[1] - 5) if p["page"] == start else usable_top(p, role)
            y1 = usable_bottom(p)
            if next_item and p["page"] == end:
                y1 = min(y1, next_item[2][1] - 3)
            if y1 > y0 + (16 if p["page"] == start else 24):
                regions.append(stored_region(pages, p, [24.0, y0, p["page_width"] - 24.0, y1]))
        if regions:
            result[n] = regions
    return result


def mcq_key(pages):
    answer = {}
    for p in list(display_pages(pages))[1:]:
        for l in p["lines"]:
            pairs = re.findall(r"(?<![\w/])([1-9]\d?)\s+([A-D])(?![\w/])", l["text"])
            if not pairs:
                continue
            x0, y0, x1, y1 = l["rect"]
            r = stored_region(pages, p, [max(0, x0 - 2), max(0, y0 - 2), min(p["page_width"], x1 + 2), min(p["page_height"], y1 + 2)])
            for n, key in pairs:
                n = int(n)
                if n in answer and answer[n]["answer"] != key:
                    raise ValueError(f"MCQ Q{n}: multiple distinct answers on the MS")
                answer[n] = dict(answer=key, regions=[r])
    return answer
