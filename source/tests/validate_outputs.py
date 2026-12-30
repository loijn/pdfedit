"""Independent visual/page-order integration test. Requires reportlab, PyMuPDF and pypdf."""
import hashlib, pathlib, subprocess, sys, time, tempfile
from reportlab.pdfgen import canvas
import fitz
from pypdf import PdfReader
cli=pathlib.Path(sys.argv[1]).resolve()
root=pathlib.Path(tempfile.mkdtemp(prefix="paperflow-tests-"))
def fixture(name,pages,bookmarks=False):
    path=root/name
    c=canvas.Canvas(str(path),pagesize=(360,280), pageCompression=1)
    for n in range(1,pages+1):
        c.setFont("Helvetica",22);c.drawString(20,230,f"{name} / page {n}")
        c.setFillColorRGB((n%3)/2,0.3,(n%5)/5);c.rect(20+n,30,170,120,fill=1,stroke=0)
        if bookmarks and n in (1,4,7):
            c.bookmarkPage(f"p{n}");c.addOutlineEntry(f"Chapter {n}",f"p{n}")
        c.showPage()
    c.save();return path
def signatures(file):
    with fitz.open(file) as doc:
        return [hashlib.sha256(p.get_pixmap(alpha=False).samples).hexdigest() for p in doc]
def run(name,*args):
    t=time.perf_counter()
    p=subprocess.run([str(cli),name,*map(str,args)],capture_output=True,text=True)
    assert p.returncode==0,p.stderr
    print(f"{name:17} {time.perf_counter()-t:.3f}s")
def folder(name):
    result=root/name;result.mkdir();return result
def contents(path):
    return [s for pdf in sorted(path.glob("*.pdf")) for s in signatures(pdf)]
a=fixture("A.pdf",9,True);b=fixture("B.pdf",9)
sa,sb=signatures(a),signatures(b)
out=root/"merged.pdf";run("merge-bookmarks",out,a,b)
assert signatures(out)==sa+sb
assert len(PdfReader(out).outline)==2
out=root/"extract.pdf";run("extract",out,"7,1,3-4",a)
assert signatures(out)==[sa[6],sa[0],sa[2],sa[3]]
out=root/"rotated.pdf";run("rotate",out,90,"2,4",a)
with fitz.open(out) as doc:
    assert [p.rotation for p in doc]==[0,90,0,90,0,0,0,0,0]
out=folder("every");run("split-every",out,4,a)
assert contents(out)==sa
assert [len(PdfReader(p).pages) for p in sorted(out.glob("*.pdf"))]==[4,4,1]
out=folder("after");run("split-after",out,"2,5",a)
assert contents(out)==sa
assert [len(PdfReader(p).pages) for p in sorted(out.glob("*.pdf"))]==[2,3,4]
out=folder("bookmarks");run("split-bookmarks",out,1,a)
assert contents(out)==sa
assert [len(PdfReader(p).pages) for p in sorted(out.glob("*.pdf"))]==[3,3,3]
out=folder("size");run("split-size",out,3200,a)
assert contents(out)==sa
assert all(p.stat().st_size<=3200 or len(PdfReader(p).pages)==1 for p in out.glob("*.pdf"))
out=root/"mix.pdf";run("mix",out,1,1,"false",a,b)
assert signatures(out)==[x for pair in zip(sa,sb) for x in pair]
out=root/"backs.pdf";run("backpages",out,"true",a,b)
assert signatures(out)==[x for pair in zip(sa,sb[::-1]) for x in pair]
# Existing files may not be silently replaced.
previous=out.read_bytes()
p=subprocess.run([str(cli),"backpages",str(out),"false",str(a),str(b)],capture_output=True)
assert p.returncode!=0 and out.read_bytes()==previous
# Representative performance workload uses vector pages (not a measured PDFsam comparison).
p1=fixture("large-a.pdf",250);p2=fixture("large-b.pdf",250)
out=root/"large-merge.pdf";run("merge",out,p1,p2)
assert len(PdfReader(out).pages)==500
print("PASS: nine operations, visual equivalence, output order, bookmarks, rotation, size cap, non-overwrite; 500-page merge")
print(root)
