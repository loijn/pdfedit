"""Check explicit stripping, output invariance, protected input fallback."""
from pathlib import Path
import tempfile, subprocess, sys, io
from PIL import Image, ImageCms, PngImagePlugin
import fitz
cli=Path(sys.argv[1]).resolve();root=Path(tempfile.mkdtemp(prefix="pf10-meta-"));out=root/"out";out.mkdir()
def run(op,*args):
    p=subprocess.run([str(cli),op,str(out),*map(str,args)],capture_output=True,text=True);print(p.stdout,p.stderr);assert p.returncode==0,p.stderr
profile=ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")).tobytes()
im=Image.new("RGB",(720,480));im.putdata([((x*3+y)%256,(y*7+x)%256,(x+y*3)%256) for y in range(480) for x in range(720)])
exif=Image.Exif();exif[274]=6;exif[271]="Secret camera";exif[270]="Private description";exif[305]="Private editor"
jpeg=root/"photo.jpg";im.save(jpeg,quality=98,exif=exif,icc_profile=profile,comment=b"private comment",xmp=b'<x:xmpmeta xmlns:x="adobe:ns:meta/">private xmp</x:xmpmeta>')
run("compress-images","--strip-metadata",jpeg)
new=out/"photo_compressed.jpg";a,b=Image.open(jpeg),Image.open(new)
assert a.tobytes()==b.tobytes();assert b.getexif()[274]==6 and 271 not in b.getexif() and 270 not in b.getexif() and 305 not in b.getexif()
assert a.info["icc_profile"]==b.info["icc_profile"] and b.info.get("comment") is None and b.info.get("xmp") is None
assert new.stat().st_size<jpeg.stat().st_size
run("compress-images","--quality=35","--strip-metadata",jpeg)
b=Image.open(out/"photo_compressed_2.jpg");assert b.getexif()[274]==6 and 271 not in b.getexif() and b.info["icc_profile"]==profile
png=root/"rgba.png";rgba=im.convert("RGBA");rgba.putalpha(127);info=PngImagePlugin.PngInfo();info.add_text("Author","Private name");info.add_itxt("Description","Secret note")
rgba.save(png,pnginfo=info,icc_profile=profile,exif=exif,compress_level=0)
run("compress-images","--strip-metadata",png)
b=Image.open(out/"rgba_compressed.png");assert rgba.tobytes()==b.tobytes();assert b.info["icc_profile"]==profile and b.getexif()[274]==6
assert "Author" not in b.text and "Description" not in b.text and 271 not in b.getexif()
# No stripping leaves EXIF and PNG text in lossless mode.
run("compress-images",jpeg,png)
assert Image.open(out/"photo_compressed_3.jpg").getexif()[271]=="Secret camera"
assert Image.open(out/"rgba_compressed_2.png").text["Author"]=="Private name"
# Never strip a motion photo with trailing attached data.
motion=root/"motion.jpg";motion.write_bytes(jpeg.read_bytes()+b"motion payload");run("compress-images","--strip-metadata","--quality=30",motion);assert (out/"motion_compressed.jpg").read_bytes()==motion.read_bytes()
# PDF document metadata and XMP removal, attachments/bookmarks/page content kept.
pdf=root/"source.pdf";doc=fitz.open();page=doc.new_page(width=400,height=500);page.insert_text((30,40),"Selectable invoice header");page.insert_image(fitz.Rect(30,70,370,300),filename=str(jpeg))
doc.new_page().insert_text((30,40),"Second page")
doc.set_metadata({"title":"Private title","author":"Private author","subject":"Private subject"})
doc.set_xml_metadata('<x:xmpmeta xmlns:x="adobe:ns:meta/">Private XMP marker</x:xmpmeta>')
xref=doc.get_new_xref();doc.update_object(xref,"<< /Type /Metadata /Subtype /XML >>");doc.update_stream(xref,b"<metadata>Private page marker</metadata>");doc.xref_set_key(doc[0].xref,"Metadata",f"{xref} 0 R")
doc.embfile_add("invoice.xml",b"<invoice><total>100</total></invoice>")
doc.set_toc([[1,"Invoice",1],[1,"Page 2",2]]);doc.save(pdf);doc.close()
run("compress-pdf","--strip-metadata",pdf)
a,b=fitz.open(pdf),fitz.open(out/"source_compressed.pdf")
assert len(a)==len(b)==2 and a.get_toc()==b.get_toc() and a.embfile_get(0)==b.embfile_get(0)
assert not b.metadata["author"] and not b.metadata["title"] and not b.get_xml_metadata()
assert b.xref_get_key(b[0].xref,"Metadata")[0]=="null"
for i in range(2):assert a[i].get_text()==b[i].get_text() and a[i].get_pixmap().samples==b[i].get_pixmap().samples
# Embedded JPEG's display-affecting orientation/ICC kept, descriptive tags removed.
old=Image.open(io.BytesIO(a.extract_image(a[0].get_images()[0][0])["image"]));new=Image.open(io.BytesIO(b.extract_image(b[0].get_images()[0][0])["image"]));assert old.tobytes()==new.tobytes();assert 271 not in new.getexif()
a.close();b.close()
run("compress-pdf","--balanced","--strip-metadata",pdf)
b=fitz.open(out/"source_compressed_2.pdf");assert not b.metadata["title"] and len(b)==2 and b[0].get_text().strip()=="Selectable invoice header";b.close()
signed=root/"signed.pdf";doc=fitz.open(pdf);xref=doc.get_new_xref();doc.update_object(xref,"<< /Type /Sig /ByteRange [0 10 20 30] /Contents <0000> >>");doc.xref_set_key(doc.pdf_catalog(),"TestSignature",f"{xref} 0 R");doc.save(signed);doc.close()
run("compress-pdf","--maximum","--strip-metadata",signed);assert (out/"signed_compressed.pdf").read_bytes()==signed.read_bytes()
print("PASS: JPEG EXIF/XMP/comments; ICC/orientation/pixels; PNG text/alpha; PDF Info/XMP/page metadata, text, bookmarks, attachments; signed and motion input protection; both quality modes")
