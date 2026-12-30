"""Verify PDF contents navigation, numerical sort and preservation using independent readers."""
import hashlib
import pathlib
import subprocess
import sys
import tempfile

import fitz
from pypdf import PdfReader, PdfWriter
from pypdf.generic import DecodedStreamObject, NameObject
from reportlab.pdfgen import canvas

cli = pathlib.Path(sys.argv[1]).resolve()
root = pathlib.Path(tempfile.mkdtemp(prefix="paperflow-v3-"))
def fixture(name, pages, n):
    path = root / name
    temp = root / "temporary.pdf"
    c = canvas.Canvas(str(temp), pagesize=(360, 280), pageCompression=1)
    for p in range(pages):
        c.setFont("Helvetica", 18)
        c.drawString(20, 230, f"Invoice {n} page {p+1}")
        c.rect(30, 30, 130+p*10, 80)
        c.showPage()
    c.save()
    writer = PdfWriter(clone_from=temp)
    writer.add_metadata({"/Title": f"Invoice {n}", "/Author": "Sample accounting office"})
    xml = f"<invoice><id>{n}</id></invoice>".encode()
    att = writer.add_attachment("invoice.xml", xml)
    xmp = (f'<?xml version="1.0"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><id>{n}</id></x:xmpmeta>').encode()
    stream = DecodedStreamObject()
    stream.set_data(xmp)
    stream[NameObject("/Type")] = NameObject("/Metadata")
    stream[NameObject("/Subtype")] = NameObject("/XML")
    writer.root_object[NameObject("/Metadata")] = writer._add_object(stream)
    writer.write(path)
    return path, xml, xmp

def run(out, *args):
    p = subprocess.run([str(cli), "merge", str(out), *map(str,args)], capture_output=True,text=True)
    assert p.returncode==0,p.stderr
    assert "Timing: read/parse" in p.stderr and "write " in p.stderr, p.stderr
    print(p.stderr, end="")
    return p.stderr
def targets(page):
    # MuPDF reports Fit destinations as 1-based strings; XYZ as zero-based integers.
    return [int(l["page"])-1 if isinstance(l["page"],str) else l["page"] for l in page.get_links()]
def pixmaps(path):
    with fitz.open(path) as d:
        return [hashlib.sha256(p.get_pixmap(alpha=False).samples).hexdigest() for p in d]
files = [fixture(f"{n}.pdf",3 if n==6 else 2,n) for n in range(1,12)]
order = files[3:] + files[:3]
out = root/"merged.pdf"
log=run(out, "--toc","--bookmarks","--sort-natural",*(p for p,_,_ in order))
assert "Warning:" not in log,log
with fitz.open(out) as d:
    assert len(d)==24
    text=d[0].get_text()
    print(text)
    assert all(f"{n}.pdf" in text for n in range(1,12))
    starts=[1+sum(3 if j==6 else 2 for j in range(1,n)) for n in range(1,12)]
    assert targets(d[0])==starts, d[0].get_links()
    assert d.get_toc()[0][1]=="Table of contents"
    assert [e[1] for e in d.get_toc()[1:]]==[f"{n}.pdf" for n in range(1,12)]
    for i, target in enumerate(starts): assert f"Invoice {i+1} page 1" in d[target].get_text()
    d[0].get_pixmap(matrix=fitz.Matrix(1.5,1.5)).save(root/"contents.png")
assert pixmaps(out)[1:]==[h for path,_,_ in files for h in pixmaps(path)]
reader=PdfReader(out)
payload={k:v[0] for k,v in reader.attachments.items()}
assert set(xml for _,xml,_ in files)=={v for k,v in payload.items() if k.endswith(".xml")}
assert set(xmp for _,_,xmp in files)=={v for k,v in payload.items() if k.endswith(".xmp")}
manifest=payload["Paperflow-source-metadata.txt"].decode()
assert "Invoice 6" in manifest and "starts on output page 12" in manifest
assert reader.metadata.author=="Sample accounting office"
# Vietnamese filenames, optional metadata/TOC, and pagination.
vi,_,_=fixture("Hóa đơn điện tử số 12.pdf",1,12)
viout=root/"vietnamese.pdf"
run(viout,"--toc","--no-metadata",vi)
with fitz.open(viout) as d:
    assert "Hóa đơn điện tử số 12.pdf" in d[0].get_text(),d[0].get_text()
    assert targets(d[0])==[1]
    d[0].get_pixmap(matrix=fitz.Matrix(1.5,1.5)).save(root/"contents-vietnamese.png")
assert len(PdfReader(viout).attachments)==0
multi=root/"multi.pdf"
run(multi,"--toc","--no-metadata",*[vi]*55)
with fitz.open(multi) as d:
    toc_count=len(d)-55
    assert toc_count>=2
    assert [t for p in list(d)[:toc_count] for t in targets(p)]==list(range(toc_count,len(d)))
no_toc=root/"no-toc.pdf"
run(no_toc,"--no-metadata",files[9][0],files[0][0])
with fitz.open(no_toc) as d: assert len(d)==4 and "Invoice 10 page 1" in d[0].get_text()
print("PASS: 11 input PDFs, filenames sorted 1–11; 23 original pages pixel-identical; linked contents; 11 invoice XML and 11 XMP streams unchanged; metadata; Unicode; multipage TOC; opt-outs; queue order.")
print(root)
