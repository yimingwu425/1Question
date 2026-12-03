#!/usr/bin/env python3
"""Synthetic (authored) PDF, schema, ZIP and real HTTP import regressions."""
from contextlib import contextmanager
from io import BytesIO
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from urllib.error import HTTPError
from urllib.request import Request, urlopen
import uuid
from zipfile import ZipFile, ZIP_DEFLATED

from common import HERE, read_json, write_json


def pdf(path, pages):
    """Small hand-authored two-page PDF, with real font geometry and no fixtures borrowed from users."""
    count = len(pages)
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>",
            f"<< /Type /Pages /Count {count} /Kids [".encode() +
            " ".join(f"{4+i*2} 0 R" for i in range(count)).encode() + b"] >>",
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    for i, lines in enumerate(pages):
        objs.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {5+i*2} 0 R >>".encode())
        data = "\n".join(
            f"BT /F1 12 Tf 1 0 0 1 50 {y} Tm ({t.replace('(', chr(92)+'(').replace(')', chr(92)+')')}) Tj ET"
            for y, t in lines).encode("ascii")
        objs.append(f"<< /Length {len(data)} >>\nstream\n".encode() + data + b"\nendstream")
    out = BytesIO()
    out.write(b"%PDF-1.4\n")
    offsets = [0]
    for i, obj in enumerate(objs, 1):
        offsets.append(out.tell())
        out.write(f"{i} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = out.tell()
    out.write(f"xref\n0 {len(offsets)}\n0000000000 65535 f \n".encode())
    for offset in offsets[1:]:
        out.write(f"{offset:010} 00000 n \n".encode())
    out.write(f"trailer\n<< /Size {len(offsets)} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    path.write_bytes(out.getvalue())


def run(script, *args, ok=True):
    done = subprocess.run([sys.executable, HERE/script, *map(str,args)], capture_output=True, text=True, timeout=90)
    if (done.returncode == 0) != ok:
        raise AssertionError(f"{script} -> {done.returncode}\n{done.stdout}\n{done.stderr}")
    return done.stdout + done.stderr


def fetch(url, path, pack=None, files=()):
    if pack or files:
        boundary = uuid.uuid4().hex
        body = BytesIO()
        for field, file in ([("pack", pack)] if pack else []) + [("sources", file) for file in files]:
            body.write(f'--{boundary}\r\nContent-Disposition: form-data; name="{field}"; filename="{file.name}"\r\nContent-Type: application/octet-stream\r\n\r\n'.encode())
            body.write(file.read_bytes() + b"\r\n")
        body.write(f"--{boundary}--\r\n".encode())
        req = Request(url+path, data=body.getvalue(), headers={
            "Content-Type":f"multipart/form-data; boundary={boundary}", "X-Study-Client":"qpack-e2e"})
    else:
        req = Request(url+path)
    try:
        with urlopen(req, timeout=25) as r:
            return r.status, json.load(r)
    except HTTPError as e:
        with e:
            raw = e.read()
        try:
            value = json.loads(raw)
        except ValueError:
            value = raw
        return e.status, value


@contextmanager
def server(path, binary):
    path.mkdir()
    data = path/"data"
    ready = path/"ready"
    with (path/"core.log").open("w+") as log:
        proc = subprocess.Popen([binary], env={**os.environ, "STUDY_ROOT":str(HERE.parents[1]),
                                               "STUDY_DATA_DIR":str(data),"STUDY_PORT":"0","STUDY_READY_FILE":str(ready)},
                                stdout=log, stderr=log)
        try:
            for _ in range(200):
                if ready.exists() and ready.stat().st_size:
                    break
                if proc.poll() is not None:
                    log.seek(0)
                    raise AssertionError(f"Core failed to start: {log.read()}")
                time.sleep(.05)
            yield ready.read_text(), data
        finally:
            if proc.poll() is None:
                proc.terminate()
            proc.wait(timeout=10)


def proposals(work):
    inventory = read_json(work/"inventory.json")
    point_id, point = next(iter(read_json(work/"syllabus.json")["points"].items()))
    for exam, pair in inventory["groups"].items():
        qp = next(s for s in inventory["sources"] if s["filename"] == pair["qp"])
        candidates = read_json(work/exam/"candidates_draft.json")
        rows = []
        for c in candidates["candidates"]:
            no = c["question_no"]
            q = dict(c, id=f"{exam}::q{no}", subject=inventory["subject"], source=Path(pair["qp"]).stem,
                     source_type="past_paper", top_no=no, marks=2 if c["mcq_answer"] is None else 1,
                     variant_dedup_key=f"test-family-{no}", title=f"Calibration question {no}",
                     qp_file_id=candidates["qp_file_id"], ms_file_id=candidates["ms_file_id"],
                     qp_pages=sorted({x["page"] for x in c["qp_regions"]}),
                     ms_pages=sorted({x["page"] for x in c["ms_regions"]}),
                     topics=["Synthetic calibration"], layout_hints=dict(
                        estimated_height_pt=200, answer_lines_recommended=2, has_diagram=False, shared_stimulus_pages=[]),
                     quality=dict(status="verified", confidence="high", exception_flags=[]))
            q.update({k:qp[k] for k in ("paper_type","year","season","component","variant")})
            q["subparts"] = [dict(ref=no, marks=q["marks"])]
            q["syllabus_tags"] = [dict(tag_id=point_id,syllabus_ref=point["syllabusRef"],tag_role="primary",
                                      weighted_marks_for_tag=q["marks"])]
            rows.append(q)
        write_json(work/exam/"proposal.json",rows)
    return rows


def fixtures(directory, variant="22", multi=False):
    directory.mkdir()
    qp = directory/f"9702_s24_qp_{variant}.pdf"
    ms = directory/f"9702_s24_ms_{variant}.pdf"
    cover = [(750,f"Physics 9702/{variant}"),(722,"May/June 2024")]
    pdf(qp,[cover,[(720,"1 Calculate voltage across the resistor. [2]"),
                   (500,"2 Explain why the current remains constant. [2]")]])
    pdf(ms,[cover + [(690,"Mark Scheme")],[(720, "1 A" if multi else "1 Two volts across resistor."),
                                         (500, "2 D" if multi else "2 Current is constant in series.")]])
    return qp, ms


class Pipeline(unittest.TestCase):
    def test_cli_and_http(self):
        with tempfile.TemporaryDirectory(prefix="1qpack-e2e-") as temporary:
            root = Path(temporary)
            sources = fixtures(root/"src")
            work, out = root/"work",root/"test.1qpack"
            self.assertIn("PASS scan: 9702; 1 pairs; 2 PDFs",run("step1_scan.py",root/"src","--out",work))
            qs = proposals(work)
            self.assertEqual(len(qs),2)
            self.assertTrue((work/"pages"/sources[0].stem/"002.png").is_file())
            path = work/"9702_s24_22"/"proposal.json"
            qs[0]["marks"] = 3
            write_json(path,qs)
            self.assertIn("9702_s24_22 Q1 subparts",run("step2_pack.py","--work",work,"--out",out,ok=False))
            self.assertFalse(out.exists())
            qs[0]["marks"] = 2
            qs[0]["qp_regions"][0]["bbox"][2] = 9999
            write_json(path,qs)
            self.assertIn("9702_s24_22 Q1 qp_regions[0].bbox",run("step2_pack.py","--work",work,"--out",out,ok=False))
            qs = proposals(work)
            result = run("step2_pack.py","--work",work,"--out",out,"--pack-id","e2e-synthetic","--model","synthetic proposal")
            self.assertIn("PASS pack: e2e-synthetic; 2 questions; embedded",result)
            binary = os.environ.get("ONEQUESTION_BIN")
            self.assertTrue(binary,"Set ONEQUESTION_BIN to the built Rust core to run real HTTP verification.")
            with server(root/"http",binary) as (url,data):
                status, preview = fetch(url,"/api/qpacks/preview",out)
                self.assertEqual(status,200,preview)
                self.assertEqual(preview["new_questions"],2)
                self.assertEqual(fetch(url,"/api/qpacks")[1]["packs"],[])
                status, scan = fetch(url,"/api/folder-scan",files=sources)
                self.assertEqual(status,200,scan)
                self.assertEqual(scan["new_questions"],2)
                status, scanned = fetch(url,"/api/questions/9702_s24_22%3A%3Aq1")
                self.assertEqual(status,200,scanned)
                self.assertEqual(scanned["status"],"unclassified")
                status, imported = fetch(url,"/api/qpacks/import",out)
                self.assertEqual(status,200,imported)
                self.assertEqual((imported["new_questions"],imported["updated_questions"]),(0,2))
                status, q = fetch(url,"/api/questions/9702_s24_22%3A%3Aq1")
                self.assertEqual(status,200,q)
                self.assertEqual(q["qp_regions"],qs[0]["qp_regions"])
                self.assertEqual(q["ms_regions"],qs[0]["ms_regions"])
                self.assertEqual(q["status"],"reviewed")
                self.assertEqual(len(list((data/"files").glob("*.pdf"))),2)
                status, bank = fetch(url,"/api/questions?subject=9702&query=voltage")
                self.assertEqual(status,200,bank)
                self.assertEqual(bank["total"],1)
                tampered = root/"tampered.1qpack"
                with ZipFile(out) as before,ZipFile(tampered,"w",ZIP_DEFLATED) as after:
                    for member in before.namelist():
                        raw = before.read(member)
                        after.writestr(member,raw + (b"\n" if member=="questions.jsonl" else b""))
                status, e = fetch(url,"/api/qpacks/import",tampered)
                self.assertEqual(status,400,e)
                self.assertIn("SHA-256",e["error"])
                other = root/"unsafe-member.1qpack"
                with ZipFile(out) as before, ZipFile(other,"w",ZIP_DEFLATED) as after:
                    for member in before.namelist():
                        after.writestr(member, before.read(member))
                    after.writestr("../../escaped.txt",b"fixture")
                self.assertEqual(fetch(url,"/api/qpacks/preview",other)[0],400)
                self.assertEqual(fetch(url,"/api/qpacks")[1]["packs"][0]["installed_questions"],2)
                self.assertEqual(fetch(url,"/api/siwc/status")[0],404)
                self.assertEqual(fetch(url,"/api/local/challenge/example")[0],404)
            ext = root/"external.1qpack"
            run("step2_pack.py","--work",work,"--out",ext,"--source-mode","external_ref")
            with server(root/"external",binary) as (url,_):
                status, preview = fetch(url,"/api/qpacks/preview",ext)
                self.assertEqual(status,200,preview)
                self.assertEqual(set(preview["missing_sources"]),{f.name for f in sources})
                self.assertFalse(preview["can_import"])
                self.assertEqual(fetch(url,"/api/qpacks/import",ext)[0],400)
                status, imported = fetch(url,"/api/qpacks/import",ext,sources)
                self.assertEqual(status,200,imported)
                self.assertEqual(imported["new_questions"],2)

    def test_mcq_and_optional_subject_pack(self):
        with tempfile.TemporaryDirectory(prefix="1qpack-mcq-") as temporary:
            root = Path(temporary)
            fixtures(root/"src","12",True)
            work, out = root/"work",root/"mcq.1qpack"
            run("step1_scan.py",root/"src","--out",work)
            answers = read_json(work/"9702_s24_12"/"mcq_draft.json")
            self.assertEqual([a["answer"] for a in answers.values()],["A","D"])
            qs = proposals(work)
            qs[0]["mcq_answer"] = "B"
            write_json(work/"9702_s24_12"/"proposal.json",qs)
            self.assertIn("mcq_answer",run("step2_pack.py","--work",work,"--out",out,ok=False))
            proposals(work)
            from common import BUNDLED_PACKS
            run("step2_pack.py","--work",work,"--out",out,"--subject-pack",BUNDLED_PACKS/"9702")
            binary = os.environ["ONEQUESTION_BIN"]
            with server(root/"http",binary) as (url,data):
                status, response = fetch(url,"/api/qpacks/import",out)
                self.assertEqual(status,200,response)
                self.assertEqual(response["new_questions"],2)
                self.assertTrue((data/"packs"/"9702"/"syllabus.json").is_file())


if __name__ == "__main__":
    unittest.main()
