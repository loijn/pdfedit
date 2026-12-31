"""Independent PDF and image compression regression, incl. no clobber."""
from pathlib import Path
import sys, tempfile, subprocess
import fitz
from PIL import Image, ImageDraw
from reportlab.pdfgen import canvas
cli=Path(sys.argv[1]).resolve()
root=Path(tempfile.mkdtemp(prefix="paperflow-compress-"))
def run(op,folder,*files,quality=None):
    folder.mkdir(exist_ok=True)
    args=[str(cli),op,str(folder)]
    if quality is not None: args.append(f"--quality={quality}")
    p=subprocess.run(args+list(map(str,files)),capture_output=True,text=True)
    assert p.returncode==0,p.stderr
    print(p.stdout.strip())
    return p
src=root/'invoice.v1.pdf'
c=canvas.Canvas(str(src),pagesize=(400,500),pageCompression=0)
for i in range(2):
    c.setFont('Helvetica',12)
    for j in range(25):
        c.drawString(30,475-j*16,f"Invoice {i+1}, selectable text: repeated line item 00001")
    c.showPage()
c.save()
# Add an attachment/metadata and a bookmark without compressing source streams.
doc=fitz.open(src);doc.embfile_add("invoice.xml",b'<invoice><total>100</total></invoice>');doc.set_toc([[1,"Invoice 1",1],[1,"Invoice 2",2]]);doc.set_metadata({"title":"Invoice test","author":"Example"});src2=root/"invoice.final.v1.pdf";doc.save(src2,deflate=False);doc.close();original=src2.read_bytes()
pdfout=root/'pdf';run("compress-pdf",pdfout,src2)
dst=pdfout/'invoice.final.v1_compressed.pdf'
assert dst.stat().st_size < src2.stat().st_size
a,b=fitz.open(src2),fitz.open(dst)
assert len(a)==len(b)==2 and a.get_toc()==b.get_toc()
assert a.metadata['title']==b.metadata['title'] and a.embfile_get(0)==b.embfile_get(0)
for i in range(len(a)):
    assert a[i].get_text()==b[i].get_text()
    assert a[i].get_pixmap().samples==b[i].get_pixmap().samples
a.close();b.close()
run("compress-pdf",pdfout,src2)
assert (pdfout/'invoice.final.v1_compressed_2.pdf').is_file() and src2.read_bytes()==original
# A signature-like PDF must be left byte-for-byte unchanged.
sig=root/"signed.pdf";doc=fitz.open(src2);xref=doc.get_new_xref();doc.update_object(xref,"<< /Type /Sig /ByteRange [0 10 20 30] /Contents <0000> >>");doc.xref_set_key(doc.pdf_catalog(),"TestSignature",f"{xref} 0 R");doc.save(sig);doc.close()
run("compress-pdf",pdfout,sig,quality=30)
assert (pdfout/'signed_compressed.pdf').read_bytes()==sig.read_bytes()
# Source images with detail, alpha, EXIF orientation and multi-page TIFF.
im=Image.new("RGB",(1200,800),"white");d=ImageDraw.Draw(im)
for y in range(20,790,20):d.text((20,y),"Example detail 0123456789",fill="black");d.line((300,y,1190,y),fill=(120,y%256,200),width=3)
png=root/"image.v1.png";im.save(png,compress_level=0)
jpg=root/"photo.jpg";exif=Image.Exif();exif[274]=6;im.save(jpg,quality=100,exif=exif)
bmp=root/"scan.bmp";im.save(bmp)
alpha=root/"alpha.png";rgba=im.convert("RGBA");rgba.putalpha(128);rgba.save(alpha,compress_level=0)
tif=root/"multi.tiff";im.save(tif,save_all=True,append_images=[im])
imgout=root/"images";run("compress-images",imgout,png,jpg,bmp,alpha,tif)
assert Image.open(imgout/"photo_compressed.jpg").tobytes()==Image.open(jpg).tobytes()
assert Image.open(imgout/"photo_compressed.jpg").getexif()[274]==6
assert (imgout/"photo_compressed.jpg").stat().st_size<=jpg.stat().st_size
assert (imgout/"multi_compressed.tiff").read_bytes()==tif.read_bytes()
for a,b in [(png,imgout/"image.v1_compressed.png"),(bmp,imgout/"scan_compressed.png"),(alpha,imgout/"alpha_compressed.png")]:
    assert b.stat().st_size<a.stat().st_size
    assert Image.open(a).mode==Image.open(b).mode and Image.open(a).tobytes()==Image.open(b).tobytes()
lossy=root/"lossy";run("compress-images",lossy,png,jpg,alpha,quality=25)
assert Image.open(lossy/"photo_compressed.jpg").getexif()[274]==6
assert Image.open(lossy/"image.v1_compressed.jpg").size==im.size
assert (lossy/"photo_compressed.jpg").stat().st_size<jpg.stat().st_size
assert (lossy/"image.v1_compressed.jpg").stat().st_size<png.stat().st_size
assert Image.open(lossy/"alpha_compressed.png").tobytes()==rgba.tobytes()
# Lossy PDF leaves original text and image geometry; no flattening.
scan=root/"scan.pdf";doc=fitz.open();p=doc.new_page(width=600,height=400);xref=p.insert_image(p.rect,filename=str(png));p.insert_text((15,15),"Selectable header");doc.save(scan,deflate=False);doc.close()
run("compress-pdf",pdfout,scan,quality=25)
out=pdfout/"scan_compressed.pdf";assert out.stat().st_size<scan.stat().st_size
a,b=fitz.open(scan),fitz.open(out);assert a[0].get_text()==b[0].get_text() and a[0].rect==b[0].rect
assert a[0].get_images()[0][2:4]==b[0].get_images()[0][2:4]
assert b.xref_get_key(b[0].get_images()[0][0],"Filter")==("name","/DCTDecode")
assert out.stat().st_size < scan.stat().st_size/2
print("PASS: lossless PDF raster/text exact; attachments and bookmarks; signed copy; output collisions; PNG/BMP/alpha exact; JPEG quality, EXIF and PDF image geometry; TIFF unchanged")
