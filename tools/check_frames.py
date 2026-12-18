"""Independently decode PNG chunks and compare against the engine's raw PPM output (stdlib only)."""
import argparse, pathlib, struct, tempfile, subprocess, zlib
p=argparse.ArgumentParser();p.add_argument('engine');p.add_argument('--fixtures',default='fixtures');a=p.parse_args()
def pixels(path):
    data=path.read_bytes();assert data.startswith(b'\x89PNG\r\n\x1a\n');pos=8;z=bytearray();shape=None
    while pos<len(data):
        n=struct.unpack_from('>I',data,pos)[0];pos+=4;t=data[pos:pos+4];d=data[pos+4:pos+4+n]
        assert zlib.crc32(t+d)==struct.unpack_from('>I',data,pos+4+n)[0]
        if t==b'IHDR':shape=struct.unpack('>IIBBBBB',d)
        if t==b'IDAT':z.extend(d)
        pos+=8+n
    assert shape is not None
    w,h,depth,kind,compression,filt,interlace=shape;assert(depth,kind,compression,filt,interlace)==(8,2,0,0,0)
    raw=zlib.decompress(z); assert len(raw)==h*(w*3+1)
    assert all(raw[y*(1+w*3)]==0 for y in range(h))
    return (w,h),b''.join(raw[y*(1+w*3)+1:(y+1)*(1+w*3)]for y in range(h))
with tempfile.TemporaryDirectory() as td:
    dest=pathlib.Path(td)
    depths=[]
    for w in (900,320):
        h=620;image=dest/'page.png';m=dest/'links.tsv';ppm=dest/'page.ppm'
        common=[a.engine,str(pathlib.Path(a.fixtures)/'index.html'),'--width',str(w),'--height',str(h)]
        subprocess.run(common+['--out',str(image),'--map',str(m)],check=True);subprocess.run(common+['--out',str(ppm)],check=True)
        shape,rgb=pixels(image);assert shape==(w,h)
        assert ppm.read_bytes()==f'P6\n{w} {h}\n255\n'.encode()+rgb
        assert rgb[0:3]==bytes.fromhex('292426') # Header ink
        assert rgb[-3:]==bytes.fromhex('eeeae2') # Root canvas
        assert bytes.fromhex('90264b') in rgb # Link color from stylesheet
        lines=m.read_text().splitlines();depths.append(int(lines[0].split('\t')[1]))
        assert any(row.endswith('study.html')for row in lines[1:])
    assert depths[1]>depths[0]
    print('PNG CRC/DEFLATE, raw-pixel equivalence, viewport, canvas color, links, reflow: OK')

