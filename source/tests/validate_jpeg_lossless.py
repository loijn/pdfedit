"""Independent lossless JPEG entropy checks, including progressive/refinement/restarts."""
from pathlib import Path
import sys, tempfile, subprocess, random
from PIL import Image, ImageDraw, ImageFile
ImageFile.MAXBLOCK=4*1024*1024
import fitz
cli=Path(sys.argv[1]).resolve()
root=Path(tempfile.mkdtemp(prefix="paperflow-jpeg-lossless-")); dst=root/"out";dst.mkdir()
rng=random.Random(125)
im=Image.new("RGB",(513,377)); im.putdata([(rng.randrange(256), (x*3+y*7)%256, (x*5+y*2)%256) for y in range(377) for x in range(513)])
exif=Image.Exif();exif[274]=6;exif[305]="Paperflow test"
sources=[]
# Duplicate a DHT to guarantee an opportunity to shrink even already-optimised progressive images.
def redundant_dht(data):
    x=data.index(b'\xff\xc4')
    n=int.from_bytes(data[x+2:x+4],"big")+2
    return data[:x]+data[x:x+n]*16+data[x:]
for prog in [False,True]:
    for samp in [0,1,2]:
        for restart in [0,7]:
            p=root/f"p{int(prog)}_s{samp}_r{restart}.jpg"
            im.save(p,quality=93,progressive=prog,subsampling=samp,restart_marker_blocks=restart,exif=exif)
            p.write_bytes(redundant_dht(p.read_bytes()))
            sources.append(p)
for mode in ["L","CMYK"]:
    p=root/f"{mode}.jpg";im.convert(mode).save(p,quality=94,progressive=True);p.write_bytes(redundant_dht(p.read_bytes()));sources.append(p)
# Already entropy optimized, standard baseline with no redundant DHT
p=root/"already.jpg";im.save(p,quality=93,optimize=True);sources.append(p)
# Auxiliary payload is deliberately copied byte-for-byte.
trail=root/"motion.jpg";trail.write_bytes(sources[0].read_bytes()+b"fake video payload");sources.append(trail)
p=subprocess.run([str(cli),"compress-images",str(dst),*map(str,sources)],capture_output=True,text=True)
assert p.returncode==0,p.stderr
print(p.stdout)
for a in sources:
    b=dst/(a.stem+"_compressed.jpg");A=Image.open(a);B=Image.open(b)
    assert A.mode==B.mode and A.size==B.size and A.tobytes()==B.tobytes(), f"Pixel mismatch: {a.name}"
    assert A.getexif().tobytes()==B.getexif().tobytes(),a
    assert b.stat().st_size<=a.stat().st_size,a
    if a.name not in ["already.jpg","motion.jpg"]:
        assert b.stat().st_size<a.stat().st_size, f"No compression: {a.name}"
    if a==trail:assert a.read_bytes()==b.read_bytes()
# Direct DCT in PDF: text, geometry, original pixels remain identical.
src=root/"source.pdf";d=fitz.open();page=d.new_page(width=513,height=377);page.insert_image(page.rect,filename=str(sources[0]));page.insert_text((20,20),"Selectable text");d.save(src);d.close()
p=subprocess.run([str(cli),"compress-pdf",str(dst),str(src)],capture_output=True,text=True);assert p.returncode==0,p.stderr
print(p.stdout)
b=dst/"source_compressed.pdf";A=fitz.open(src);B=fitz.open(b)
assert A[0].get_text()==B[0].get_text() and A[0].get_pixmap().samples==B[0].get_pixmap().samples
assert b.stat().st_size<src.stat().st_size
print("PASS: exact JPEG decoded pixels; baseline/progressive, sampling, restart, grayscale/CMYK, EXIF; lossless DCT in PDF; safe fallback")
