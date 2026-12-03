#!/usr/bin/env python3
"""Integration test: exact source crops, page guard, preview and printed bundle bytes."""
import hashlib
import io
import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from zipfile import ZipFile

from common import write_json
from test_qpack_pipeline import fetch, pdf, proposals, run, server

FILES = ["01_Student_Paper.pdf", "02_Mark_Scheme.pdf", "03_Syllabus_Summary.pdf"]


def rotated_ms(path):
    """A native portrait page with landscape ink and inherited PDF rotation."""
    pages = [
        [(527, "Physics 9702/22"), (506, "May/June 2024"), (482, "Mark Scheme")],
        [(490, "1 Two volts across resistor."), (344, "2 Current is constant in series.")],
    ]
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Count 2 /Kids [4 0 R 6 0 R] /Rotate 90 >>",
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    for i, lines in enumerate(pages):
        objs.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {5+i*2} 0 R >>".encode())
        stream = "\n".join(f"BT /F1 12 Tf 0 1 -1 0 {595-y} 50 Tm ({text}) Tj ET" for y,text in lines).encode()
        objs.append(f"<< /Length {len(stream)} >>\nstream\n".encode()+stream+b"\nendstream")
    out=io.BytesIO()
    out.write(b"%PDF-1.4\n")
    offsets=[0]
    for i,obj in enumerate(objs,1):
        offsets.append(out.tell())
        out.write(f"{i} 0 obj\n".encode()+obj+b"\nendobj\n")
    xref=out.tell()
    out.write(f"xref\n0 {len(offsets)}\n0000000000 65535 f \n".encode())
    for offset in offsets[1:]:
        out.write(f"{offset:010} 00000 n \n".encode())
    out.write(f"trailer\n<< /Size {len(offsets)} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    path.write_bytes(out.getvalue())

def http(url, path, data=None, method=None):
    raw = None if data is None else json.dumps(data).encode()
    request = Request(url + path, data=raw, method=method, headers={
        "Content-Type": "application/json", "X-Study-Client": "layout-e2e",
    })
    try:
        with urlopen(request, timeout=155) as response:
            value = response.read()
            if response.headers.get_content_type() == "application/json":
                value = json.loads(value)
            return response.status, value
    except HTTPError as error:
        with error:
            return error.code, error.read().decode(errors="replace")


def pdf_pages(path):
    text = subprocess.check_output(["pdftotext", "-layout", path, "-"]).decode()
    return text.rstrip("\f").split("\f")


class Layout(unittest.TestCase):
    def test_layouts(self):
        binary = os.environ["ONEQUESTION_BIN"]
        with tempfile.TemporaryDirectory(prefix="1question-print-e2e-") as temp:
            root = Path(temp)
            source = root / "sources"
            source.mkdir()
            cover = [(751, "Physics 9702/22"), (722, "May/June 2024")]
            qp, ms = source/"9702_s24_qp_22.pdf", source/"9702_s24_ms_22.pdf"
            pdf(qp, [
                cover,
                [(720, "1 Calculate voltage across the resistor. [2]"), (365, "Voltmeter diagram caption."),
                 (113, "FORBIDDEN OUTSIDE CROP")],
                [(720, "2 Explain why the current remains constant. [2]"), (365, "Series circuit diagram caption.")],
            ])
            rotated_ms(ms)
            before = [hashlib.sha256(f.read_bytes()).hexdigest() for f in (qp,ms)]
            work, pack = root/"work", root/"print.1qpack"
            run("step1_scan.py",source,"--out",work)
            rows = proposals(work)
            self.assertEqual(len(rows),2)
            for q in rows:
                page = int(q["question_no"]) + 1
                q["qp_regions"] = [dict(page=page,bbox=[24.,110.,570.,710.],page_width=595.,page_height=842.)]
                q["qp_pages"] = [page]
                q["stem_text"] = q["stem_text"].replace("FORBIDDEN OUTSIDE CROP","").strip()
                q["layout_hints"]["has_diagram"] = True
                q["layout_hints"]["answer_lines_recommended"] = 4
            write_json(work/"9702_s24_22"/"proposal.json",rows)
            run("step2_pack.py","--work",work,"--out",pack)
            output = Path(os.environ["ONEQUESTION_PRINT_OUTPUT"]) if os.environ.get("ONEQUESTION_PRINT_OUTPUT") else root/"print"
            output.mkdir(parents=True,exist_ok=True)
            with server(root/"http",binary) as (address,data):
                self.assertEqual(fetch(address,"/api/qpacks/import",pack)[0],200)
                for style in ["compact","exam","wide"]:
                    ids = [f"9702_s24_22::q{i}" for i in (2,1)]
                    path = "/api/compositions"
                    body = {
                        "subject":"9702","paperType":"paper2","yearFrom":2024,"yearTo":2024,
                        "mode":"assignment","targetMarks":4,"title":"Layout regression",
                        "layout":{"style":style,"cover":style=="exam","subtitle":"Period 2" + " A"*46,"minutes":22},
                        "lockedQuestionIds":ids,
                    }
                    status, composed = http(address,path,body)
                    self.assertEqual(status,200,composed)
                    self.assertEqual(composed["lockedQuestions"],2)
                    identifier = composed["id"]
                    path += "/"+identifier
                    if style == "exam":
                        for invalid in ["界"*101, "Period\t2"]:
                            layout = {**body["layout"], "subtitle":invalid}
                            create_err = http(address,"/api/compositions",{**body,"layout":layout})
                            edit_err = http(address,path,{"action":"layout","layout":layout},"PATCH")
                            self.assertEqual(create_err[0],400,create_err)
                            self.assertEqual(edit_err,create_err)
                        layout = {**body["layout"], "subtitle":"Period 2" + " B"*46}
                        st, edited = http(address,path,{"action":"layout","layout":layout},"PATCH")
                        self.assertEqual(st,200,edited)
                        self.assertEqual(edited["layout"]["subtitle"],layout["subtitle"])
                        path = "/api/compositions/"+edited["id"]
                    st, preview = http(address,path+"/render-preview",{"all":True})
                    self.assertEqual(st,200,preview)
                    total = preview["totalPages"]
                    self.assertEqual(len(preview["pages"]),total)
                    self.assertGreaterEqual(total,2 + (style=="exam"))
                    self.assertEqual(http(address,path+"/render-preview",{"pages":[0]})[0],400)
                    self.assertEqual(http(address,path+"/render-preview",{"pages":[1,1]})[0],400)
                    st, png = http(address, preview["pages"][0]["url"])
                    self.assertEqual(st,200)
                    self.assertTrue(png.startswith(b"\x89PNG"))
                    sub=output/style
                    sub.mkdir(exist_ok=True)
                    (sub/"preview.png").write_bytes(png)
                    st, downloaded = http(address,path+"/download")
                    self.assertEqual(st,200,downloaded if isinstance(downloaded,str) else "")
                    with ZipFile(io.BytesIO(downloaded)) as z:
                        self.assertEqual(z.namelist(),FILES)
                        z.extractall(sub)
                    student, teacher, report = [pdf_pages(sub/f) for f in FILES]
                    self.assertEqual(len(student),total)
                    self.assertEqual(len(report),1)
                    self.assertEqual(preview["document"], "student")
                    self.assertEqual(http(address,path+"/render-preview/1"),(200,png))
                    seen_pngs = {png}
                    for document, filename, pages in [("mark_scheme",FILES[1],teacher),("summary",FILES[2],report)]:
                        st,other = http(address,path+"/render-preview",{"document":document,"all":True})
                        self.assertEqual(st,200,other)
                        self.assertEqual(other["document"],document)
                        self.assertEqual(other["totalPages"],len(pages))
                        self.assertEqual(len(other["pages"]),len(pages))
                        st, image = http(address,other["pages"][0]["url"])
                        self.assertEqual(st,200)
                        self.assertNotIn(image,seen_pngs)
                        seen_pngs.add(image)
                        direct = sub/(document+"-verification.png")
                        subprocess.run([os.environ["STUDY_PDFCRAFT_BIN"],"render",sub/filename,
                            "--page","1","--dpi","120","--out",direct],check=True,capture_output=True)
                        self.assertEqual(image,direct.read_bytes())
                    self.assertEqual(http(address,path+"/render-preview/unknown/1")[0],404)
                    all_qp = "\n".join(student)
                    all_ms = "\n".join(teacher)
                    self.assertIn("22 min",all_qp)
                    self.assertIn("Layout regression",all_qp)
                    self.assertIn("Period 2",all_qp)
                    self.assertNotIn("FORBIDDEN OUTSIDE CROP",all_qp)
                    self.assertRegex(all_qp,re.compile(r"Q1.*Series circuit diagram caption.",re.S))
                    self.assertRegex(all_qp,re.compile(r"Q2.*Voltmeter diagram caption.",re.S))
                    self.assertLess(all_qp.index("Series circuit"),all_qp.index("Voltmeter diagram"))
                    self.assertLess(all_ms.index("Current is constant"),all_ms.index("Two volts"))
                    self.assertRegex(all_ms,re.compile(r"Q1.*Current is constant in series.",re.S))
                    self.assertRegex(all_ms,re.compile(r"Q2.*Two volts across resistor.",re.S))
                    self.assertIn("Syllabus distribution",report[0])
                    self.assertIn("100.0%",report[0])
                    self.assertEqual("Notes" in all_qp, style=="wide")
                    self.assertEqual("Candidate name:" in all_qp,style=="exam")
                    self.assertTrue(all(len(re.findall(r"(?m)^Q[12] +\[Total", p)) <= 1 for p in student))
                    # Preview is the PdfCraft render of the exact same exported source bytes.
                    verifier=sub/"verification.png"
                    subprocess.run([os.environ["STUDY_PDFCRAFT_BIN"],"render",sub/FILES[0],
                        "--page","1","--dpi","120","--out",verifier],check=True,capture_output=True)
                    self.assertEqual(png,verifier.read_bytes())
                    st,saved = http(address,path+"/export",{"format":"folder"})
                    self.assertEqual(st,200,saved)
                    self.assertEqual(saved["format"],"folder")
                    for f in FILES:
                        self.assertEqual((Path(saved["path"])/f).read_bytes(),(sub/f).read_bytes())
            self.assertEqual(before,[hashlib.sha256(f.read_bytes()).hexdigest() for f in (qp,ms)])


if __name__=="__main__":
    unittest.main()
