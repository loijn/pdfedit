"""Independent image-to-PDF and selected-page regression tests."""
import pathlib, tempfile, subprocess, sys
from PIL import Image, ImageDraw
import fitz
from reportlab.pdfgen.canvas import Canvas
root=pathlib.Path(tempfile.mkdtemp(prefix="paperflow-images-"))
cli=pathlib.Path(sys.argv[1]).resolve()
def run(op,out,*args,ok=True):
    p=subprocess.run([str(cli),op,str(out),*map(str,args)],capture_output=True,text=True)
    assert (p.returncode==0)==ok,p.stderr
    return p
colors=[(25,110,180),(210,60,60),(40,160,100),(120,70,160),(200,130,50),(18,80,165),(50,40,120)]
formats=[('1.png','PNG'),('2.jpg','JPEG'),('3.bmp','BMP'),('4.tiff','TIFF'),('5.ppm','PPM'),('6.tga','TGA'),('10.ico','ICO')]
files=[]
for (name,fmt),color in zip(formats,colors):
    file=root/name
    im=Image.new('RGB',(64,48),color)
    ImageDraw.Draw(im).rectangle((0,0,12,12),fill='white')
    if fmt=='ICO':
        im=Image.new('RGBA',(48,48),color+(255,));im.save(file,fmt,sizes=[(48,48)])
    else:im.save(file,fmt)
    files.append(file)
alpha=root/'11.png'
im=Image.new('RGBA',(64,48),(255,0,0,0))
ImageDraw.Draw(im).rectangle((0,0,31,47),fill=(255,0,0,128))
im.save(alpha);files.append(alpha)
out=root/'image-size.pdf'
run('images-to-pdf',out,'--image-size','--sort-natural',*files[::-1])
with fitz.open(out) as d:
    assert len(d)==len(files)
    for i,(p,src) in enumerate(zip(d,files)):
        im=Image.open(src)
        assert round(p.rect.width)==im.width and round(p.rect.height)==im.height,(i,p.rect,im.size)
        pix=p.get_pixmap(alpha=False)
        if i<len(colors):
            target=colors[i]
            actual=pix.pixel(pix.width//2,pix.height//2)
            assert max(abs(a-b) for a,b in zip(actual,target))<=5,(i,actual,target)
        else:
            assert pix.pixel(50,20)==(255,255,255)
            actual=pix.pixel(10,20)
            assert max(abs(a-b) for a,b in zip(actual,(255,127,127)))<=1,actual
a4=root/'A4.pdf'
portrait=root/'portrait.png';Image.new('RGB',(30,80),'blue').save(portrait)
run('images-to-pdf',a4,files[0],portrait)
with fitz.open(a4) as d:
    assert d[0].rect.width>d[0].rect.height
    assert d[1].rect.width<d[1].rect.height
    assert abs(max(d[0].rect.width,d[0].rect.height)-841.89)<0.1
# EXIF rotation
rot=root/'rotated.jpg'
im=Image.new('RGB',(20,50),'green');exif=im.getexif();exif[274]=6;im.save(rot,exif=exif)
rot_out=root/'rotated.pdf';run('images-to-pdf',rot_out,'--image-size',rot)
with fitz.open(rot_out) as d:assert round(d[0].rect.width)==50 and round(d[0].rect.height)==20
# Invalid input leaves no output, non-overwrite.
before=out.read_bytes();run('images-to-pdf',out,files[0],ok=False);assert out.read_bytes()==before
bad=root/'bad.png';bad.write_text('invalid image')
missing=root/'bad.pdf';run('images-to-pdf',missing,files[0],bad,ok=False);assert not missing.exists()
# Source PDF content remains actual text and exact raster rendering after page selection.
source=root/'EditorExample.pdf'
c=Canvas(str(source),pagesize=(420,595))
for i in range(1,9):
    c.setFont('Helvetica-Bold',22);c.drawString(30,540,f'INVOICE SAMPLE {i:02d}')
    c.setFont('Helvetica',12);c.drawString(30,512,'Customer: Example company')
    for y in range(460,180,-25):
        c.line(30,y,390,y)
    c.setFillColorRGB(.06,.42,.40);c.rect(30,80,100+i*10,60,fill=1,stroke=0)
    c.showPage()
c.save()
selected=root/'Selected.pdf';run('extract',selected,'1-2,4-5,8',source)
with fitz.open(source) as original,fitz.open(selected) as kept:
    assert len(kept)==5
    for i,j in enumerate([0,1,3,4,7]):
        assert original[j].get_pixmap().samples==kept[i].get_pixmap().samples
        assert original[j].get_text()==kept[i].get_text()
print('PASS: seven raster formats, image-sized and A4 output, EXIF orientation, transparency, ordering, exact selected PDF text/raster matches, atomic errors, no overwrite')
print(root)
