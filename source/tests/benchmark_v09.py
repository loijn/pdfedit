import sys,time,subprocess,tempfile,shutil,json,statistics
from pathlib import Path
from PIL import Image
from reportlab.pdfgen import canvas
import numpy as np
root=Path(sys.argv[1]); old=root/'.build/v8baseline/paperflow-cli'; new=root/'.build/paperflow-linux/release/paperflow-cli'
fixtures=root/'.build/paperflow-performance'; work=Path(tempfile.mkdtemp(prefix='pf9bench-'))
# fresh deterministic synthetic workloads.
pdf=work/'500pages.pdf';c=canvas.Canvas(str(pdf),pagesize=(420,600),pageCompression=1)
for i in range(500):
 c.drawString(20,550,f'Page {i+1}')
 for j in range(15):c.drawString(20,520-20*j,'Example invoice row, original selectable text 0123456789')
 c.showPage()
c.save()
pngs=[]
x,y=np.meshgrid(np.arange(1600,dtype=np.uint32),np.arange(1000,dtype=np.uint32))
for i in range(8):
 img=np.stack(((x//7+y+i*5)%256,(x+y//3+i*9)%256,((x//10)*(y//10)+i)%256),axis=-1).astype(np.uint8)
 p=work/f'lossless{i}.png';Image.fromarray(img).save(p,compress_level=0);pngs.append(p)
# 8 MB-like photo texture with unoptimized entropy, preserving DCT coefficients.
rng=np.random.default_rng(913)
photodata=rng.integers(0,256,(2800,3800,3),dtype=np.uint8)
photo=work/'photo.jpg';Image.fromarray(photodata).save(photo,quality=95,optimize=False)
xmls=[]
for i in range(60):
 p=work/f'{i}.xml';p.write_text('<?xml version="1.0" encoding="UTF-8"?><Invoice>'+''.join(f'<Line id="{j}"><Name>Example item {j}</Name><Amount>12000</Amount></Line>' for j in range(240))+'</Invoice>');xmls.append(p)
jobs={
 'merge_11_pdfs':('merge',False,['--toc',*sorted((root/'.build/paperflow-v6-fixtures').glob('[0-9]*.pdf'))]),
 'split_500_pages':('split-every',True,['5',pdf]),
 'images_to_pdf_56_jpegs':('images-to-pdf',False,[fixtures/f'{i}.jpg' for i in range(1,57)]),
 'images_to_pdf_mixed_56':('images-to-pdf',False,[fixtures/f'{i}.png' if i%4==0 else fixtures/f'{i}.jpg' for i in range(1,57)]),
 'lossless_png_8':('compress-images',True,pngs),
 'merge_60_xml':('merge-xml',False,xmls),
}
results={}
for name,(op,folder,args) in jobs.items():
 times={8:[],9:[]}
 for rep in range(3):
  for version,exe in ([(8,old),(9,new)] if rep%2==0 else [(9,new),(8,old)]):
   out=work/f'output-{version}-{rep}'
   if folder:out.mkdir()
   else:out=out.with_suffix('.xml' if op=='merge-xml' else '.pdf')
   t=time.perf_counter();p=subprocess.run([str(exe),op,str(out),*map(str,args)],capture_output=True,text=True);elapsed=time.perf_counter()-t
   if p.returncode:raise RuntimeError(p.stderr[-2000:])
   times[version].append(elapsed)
   if folder:shutil.rmtree(out)
   else:out.unlink()
 a=statistics.median(times[8]);b=statistics.median(times[9])
 results[name]={'v0.8.0_seconds':round(a,4),'v0.9.0_seconds':round(b,4),'speedup':round(a/b,2),'runs':times}
 print(name,results[name],flush=True)
out=work/'photo-out';out.mkdir()
t=time.perf_counter();p=subprocess.run([str(new),'compress-images',str(out),str(photo)],capture_output=True,text=True);assert p.returncode==0,p.stderr
res=out/'photo_compressed.jpg'
assert Image.open(photo).tobytes()==Image.open(res).tobytes()
results['jpeg_lossless_example']={'before_bytes':photo.stat().st_size,'after_bytes':res.stat().st_size,'reduction_pct':round((1-res.stat().st_size/photo.stat().st_size)*100,2),'seconds':round(time.perf_counter()-t,3)}
print('JPEG example:',results['jpeg_lossless_example'],flush=True)
(root/'PDF_Workbench_Rust/tests/benchmark_v09_results.json').write_text(json.dumps({'note':'Synthetic Linux release benchmarks, three alternating trials; timings vary by machine. JPEG example includes independent verification time.','results':results},indent=2))
shutil.rmtree(work)
