"""Illustrative cross-platform rendering of the wizard layout (not a Windows screenshot)."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont
import sys
root = Path(__file__).resolve().parents[1]
S = 2
def make(page, dark):
    bg,card,edge,ink,muted,accent,onaccent,rail,railtext,railmute,railactive,railink = (
        ('#141e24','#1d2a31','#374a51','#e8f2f1','#a9bbbe','#77e5c8','#102f30','#101c22','#e9f6f5','#9dafb2','#233c41','#86e8d0')
        if dark else
        ('#f5f8f7','#ffffff','#d9e3e0','#1a3034','#52666a','#0b7769','#ffffff','#163239','#e9f6f5','#a4bebd','#23484c','#86e8d0'))
    im=Image.new('RGB',(860*S,560*S),bg); d=ImageDraw.Draw(im)
    def box(x,y,w,h): return tuple(round(v*S) for v in (x,y+32,x+w,y+h+32))
    def fill(x,y,w,h,c): d.rectangle(box(x,y,w,h),fill=c)
    def rr(x,y,w,h,r,c,b=None):d.rounded_rectangle(box(x,y,w,h),r*S,fill=c,outline=b,width=S)
    def txt(s,x,y,size,c,b=False,anchor='lt'):
        f=ImageFont.truetype(str(root/'assets'/('Inter-Bold.ttf' if b else 'Inter-Regular.ttf')),size*S)
        d.text((x*S,(y+32)*S),s,font=f,fill=c,anchor=anchor)
    def ln(x,y,x2,y2,c,th=1):d.line([(x*S,(y+32)*S),(x2*S,(y2+32)*S)],fill=c,width=th*S)
    def tick(x,y,c,size):ln(x,y+size/2,x+size/3,y+size,c,2);ln(x+size/3,y+size,x+size,y,c,2)
    fill(0,-32,860,32,rail if dark else '#fafcfc')
    txt('Paper Setup',14,-24,12,railtext if dark else ink)
    txt('−     ×',839,-25,16,railtext if dark else ink,anchor='rt')
    fill(0,0,250,528,rail)
    icon=Image.open(root/'assets/paperflow-icon.png').convert('RGBA'); icon.thumbnail((46*S,46*S),Image.Resampling.LANCZOS)
    im.paste(icon,(26*S,(30+32)*S),icon)
    txt('Paper',84,33,24,railtext,True);txt('Setup  ·  0.17.2',85,65,12,railmute)
    ln(47,149,47,331,railactive,2)
    for i,n in enumerate(['Welcome','Installation options','Installing','Complete']):
        y=139+i*63
        if i==page:rr(18,y-11,214,48,12,railactive)
        rr(33,y,28,28,14,railink if i<=page else railactive)
        if i<page:tick(40,y+7,rail,12)
        else:txt(str(i+1),47,y+14,14,rail if i<=page else railmute,True,'mm')
        txt(n,76,y+6,14,railink if i<=page else railmute,i==page)
    ln(25,452,225,452,railactive)
    txt('Local installation',26,472,14,railtext,True);txt('Just for this Windows account',26,494,12,railmute)
    headings=['Welcome to Paper','Installation options','Installing Paper…','Paper is ready']
    desc=['Your PDF, image and XML tools, ready to use offline.',
          'Choose how Paper will be available on your computer.',
          'This should only take a moment. Keep this window open.',
          'Open Paper and get back to your documents.']
    txt(headings[page],286,49,32,ink,True);txt(desc[page],286,104,14,muted)
    if page==0:
        rr(286,162,538,214,16,card,edge)
        for j,(title,detail) in enumerate([('Paper 0.17.2','Desktop app and command-line tools'),('Offline by design','No account, internet connection or background service.'),('Windows 10 / 11 · 64-bit','Installs for your account; no administrator access needed.')]):
            y=182+j*65;txt(title,307,y,14,ink,True);txt(detail,307,y+24,14,muted)
            if j<2:ln(308,y+57,798,y+57,edge)
    elif page==1:
        txt('Install location',286,158,14,ink,True);rr(286,188,538,43,10,card,edge)
        txt(r'C:\Users\YourName\AppData\Local\Programs\Paper',298,202,14,ink)
        txt('Managed per-user folder · approximately 20 MB required',286,239,12,muted)
        rr(286,280,538,124,16,card,edge);txt('Shortcuts',304,296,14,ink,True)
        rr(305,332,18,18,5,card,muted);txt('Create a desktop shortcut',334,334,14,ink)
        txt('Start menu shortcut is included.',304,370,12,muted)
    elif page==2:
        rr(286,176,538,173,16,card,edge)
        txt('Finalizing application files…',306,200,14,ink,True)
        txt('78%',804,243,14,muted,anchor='rt')
        rr(306,273,498,12,6,edge);rr(306,273,388,12,6,accent)
        txt('All files are included in this installer.',306,305,12,muted)
    else:
        rr(286,170,538,180,16,card,edge);rr(306,191,54,54,27,'#263c3c' if dark else '#def1e9')
        tick(321,207,accent,24);txt('Installation complete',376,196,14,ink,True)
        txt('Paper is available from the Start menu.',376,222,14,muted)
        txt('Version 0.17.2 · Windows x64',306,292,12,muted)
        rr(287,378,18,18,5,accent);tick(291,381,onaccent,10)
        txt('Launch Paper when setup closes',316,380,14,ink)
    ln(250,452,860,452,edge)
    def btn(text,x,w,primary=False):
        rr(x,470,w,40,11,accent if primary else card,accent if primary else edge)
        txt(text,x+w/2,490,14,onaccent if primary else ink,True,'mm')
    if page==1:
        txt('No admin access needed',286,481,12,muted);btn('Back',435,102)
    if page<2:btn('Cancel',549,124);btn('Continue' if page==0 else 'Install',685,139,True)
    elif page==3:btn('Finish',685,139,True)
    return im.resize((860,560),Image.Resampling.LANCZOS)

dest=Path(sys.argv[1])
sheet=Image.new('RGB',(1760,1160),'#dde8e7')
for i in range(4):
    sheet.paste(make(i,i%2==1),(13+(i%2)*874,13+(i//2)*574))
sheet.save(dest)
