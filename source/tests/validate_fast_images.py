"""Independent regression tests for direct JPEG/PNG embedding, EXIF and fallback."""
import pathlib, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageOps
import fitz
import numpy as np
root=pathlib.Path(tempfile.mkdtemp(prefix="paperflow-image-fast-"))
cli=pathlib.Path(sys.argv[1]).resolve()
def run(out,*files,ok=True):
    p=subprocess.run([str(cli),"images-to-pdf",str(out),"--image-size",*map(str,files)],capture_output=True,text=True)
    assert (p.returncode==0)==ok,p.stderr
    return p
# Test every EXIF orientation on the same asymmetric colored image.
im=Image.new("RGB",(96,64))
d=ImageDraw.Draw(im)
d.rectangle((0,0,47,31),fill=(230,25,25))
d.rectangle((48,0,95,31),fill=(25,230,25))
d.rectangle((0,32,47,63),fill=(25,25,230))
d.rectangle((48,32,95,63),fill=(220,220,20))
files=[]
for ori in range(1,9):
    f=root/f"orientation-{ori}.jpg"
    exif=im.getexif(); exif[274]=ori
    im.save(f,"JPEG",quality=95,subsampling=0,progressive=ori%2==0,exif=exif)
    files.append(f)
gray=root/"gray.jpg";im.convert("L").save(gray);files.append(gray)
# Non-interlaced PNGs, exact pixels including filtered rows; grayscale.
rgb=root/"rgb.png";im.save(rgb);files.append(rgb)
gray_png=root/"gray.png";im.convert("L").save(gray_png);files.append(gray_png)
alpha=root/"alpha.png"
Image.new("RGBA",(96,64),(255,0,100,128)).save(alpha);files.append(alpha)
palette=root/"palette.png";im.convert("P",palette=Image.Palette.ADAPTIVE).save(palette);files.append(palette)
out=root/"converted.pdf"
p=run(out,*files)
print(p.stderr)
assert "11 of 13 images embedded directly" in p.stderr,p.stderr
with fitz.open(out) as pdf:
    assert len(pdf)==len(files)
    for i,(page,src) in enumerate(zip(pdf,files)):
        expected=ImageOps.exif_transpose(Image.open(src)).convert("RGBA")
        bg=Image.new("RGBA",expected.size,"white");bg.alpha_composite(expected)
        expected=bg.convert("RGB")
        assert (round(page.rect.width),round(page.rect.height))==expected.size,(i,page.rect,expected.size)
        px=page.get_pixmap(alpha=False)
        actual=np.frombuffer(px.samples,np.uint8).reshape((px.height,px.width,3))
        exp=np.array(expected)
        # JPEG viewers can differ slightly in inverse-DCT rounding.
        if src.suffix==".jpg":
            assert np.abs(actual.astype(int)-exp.astype(int)).mean()<3.0,(i,np.abs(actual.astype(int)-exp.astype(int)).mean())
            for x,y in [(10,10),(expected.width-10,10),(10,expected.height-10),(expected.width-10,expected.height-10)]:
                assert np.abs(actual[y,x].astype(int)-exp[y,x].astype(int)).max()<=5,(i,x,y,actual[y,x],exp[y,x])
        else:assert np.abs(actual.astype(int)-exp.astype(int)).max()<=1,(i,actual,exp)
        ref=page.get_images()[0][0]
        if i<9:assert "DCTDecode" in pdf.xref_get_key(ref,"Filter")[1]
        if i in (9,10):assert "FlateDecode" in pdf.xref_get_key(ref,"Filter")[1] and "15" in pdf.xref_get_key(ref,"DecodeParms")[1]
        if src.suffix==".jpg":
            assert b"Exif\0\0" not in pdf.xref_stream_raw(ref)
# Invalid and incomplete PNG/JPEG input must not create partial outputs.
bad=root/"invalid.png";bad.write_bytes(b"\x89PNG\r\n\x1a\n"+b"broken")
unused=root/"failed.pdf";run(unused,files[0],bad,ok=False);assert not unused.exists()
print("PASS: JPEG direct (progressive, grayscale and all 8 EXIF orientations), PNG predictor exact pixels, alpha/palette fallback, metadata stripping, invalid input safety.")
