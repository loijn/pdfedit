"""Independent XML merge tests, no third-party Python dependencies."""
import pathlib
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
cli=pathlib.Path(sys.argv[1]).resolve()
root=pathlib.Path(tempfile.mkdtemp(prefix="paperflow-xml-tests-"))
def make(name,data,encoding=None):
    path=root/name
    path.write_bytes(data if isinstance(data,bytes) else data.encode(encoding or "utf-8"))
    return path
invoice1='<HDon xmlns="urn:invoice" xmlns:ds="http://www.w3.org/2000/09/xmldsig#">\n  <MST>0100000030</MST>\n  <TongTien>1.234,50</TongTien>\n  <Ten>Hóa đơn &amp; dịch vụ</Ten>\n  <ds:Signature><ds:SignatureValue>FAKE</ds:SignatureValue></ds:Signature>\n</HDon>'
invoice2='<HDon xmlns="urn:invoice"><MST>0100000040</MST><GhiChu><![CDATA[<Invoice> không sửa]]></GhiChu></HDon>'
invoice10='<n:invoice xmlns:n="urn:other" attr="a &quot; b"><n:number>0010</n:number><!-- keep --></n:invoice>'
a=make('1.xml','<?xml version="1.0" encoding="UTF-8"?>\n'+invoice1)
b=make('2.xml','<?xml version="1.0" encoding="UTF-16"?>\n'+invoice2,'utf-16')
c=make('10.xml',b'\xef\xbb\xbf'+('<?xml version="1.0"?>\n'+invoice10).encode())
def run(out,*args,success=True):
    p=subprocess.run([str(cli),'merge-xml',str(out),*map(str,args)],capture_output=True,text=True)
    assert (p.returncode==0)==success, p.stderr
    return p
out=root/'combined.xml'
r=run(out,'--sort-natural',c,b,a)
assert 'digital signature' in r.stderr,r.stderr
assert '3 XML documents' in r.stdout,r.stdout
d=ET.parse(out).getroot()
assert d.tag=='MergedDocuments'
assert [e.attrib['filename'] for e in d]==['1.xml','2.xml','10.xml']
assert [e[0].tag for e in d]==['{urn:invoice}HDon','{urn:invoice}HDon','{urn:other}invoice']
assert d[0][0].find('{urn:invoice}MST').text=='0100000030'
assert d[0][0].find('{urn:invoice}TongTien').text=='1.234,50'
assert d[1][0].find('{urn:invoice}GhiChu').text=='<Invoice> không sửa'
assert d[2][0].attrib['attr']=='a " b'
# Check lexical preservation of each original root.
s=out.read_text()
assert invoice1 in s and invoice2 in s and invoice10 in s
assert s.count('<?xml version=')==1
# No original overwritten, output cannot be clobbered.
previous=out.read_bytes()
run(out,a,success=False)
assert out.read_bytes()==previous
assert a.read_text().endswith(invoice1)
direct=root/'direct.xml'
run(direct,'--no-filenames',c,a)
assert [e.tag for e in ET.parse(direct).getroot()]==['{urn:other}invoice','{urn:invoice}HDon']
escaped=make('A & B.xml','<a> 00 &lt; 10 </a>')
escaped_out=root/'escaped.xml'
run(escaped_out,escaped)
assert ET.parse(escaped_out).getroot()[0].attrib['filename']=='A & B.xml'
# Reject unsafe/invalid documents, and don't leave partial final files.
bad=[
'<a/><b/>', '<a><b></a>', '<a a="1" a="2"/>', '<q:a/>',
'<!DOCTYPE a [<!ENTITY test "ok">]><a>&test;</a>',
'<!DOCTYPE a SYSTEM "https://example.org/external.dtd"><a/>',
'<a>&unknown;</a>', 'outside <a/>', '<a/> outside',
'<?xml version="1.1"?><a/>','<?xml version="1.0" encoding="ISO-8859-1"?><a/>',
'<?xml version="1.0" bogus="yes"?><a/>',
'',
]
for i,x in enumerate(bad):
    p=make(f'bad{i}.xml',x)
    dest=root/f'rejected{i}.xml'
    run(dest,a,p,success=False)
    assert not dest.exists(),dest
print('PASS: natural ordering, UTF-8/BOM/UTF-16, namespaces, exact values and lexical source root preservation, CDATA, signature warning, optional wrappers, filename escaping, malformed XML/DTD refusal, no-clobber, atomic failure')
print(root)
