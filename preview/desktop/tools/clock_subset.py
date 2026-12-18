"""Build the six small clock-only TrueType subsets from OFL sources, retaining variable axes.
Usage: python clock_subset.py FACE IN.ttf LICENSE.txt OUTDIR
Never rename, alter or package a proprietary system font. The normal UI uses unmodified Inter.
"""
import argparse, hashlib, pathlib, shutil
from fontTools import subset
from fontTools.ttLib import TTFont
p=argparse.ArgumentParser();p.add_argument('face',choices='Round Editorial EditorialBold Handwritten Poster Mono'.split());p.add_argument('font',type=pathlib.Path);p.add_argument('license',type=pathlib.Path);p.add_argument('out',type=pathlib.Path);a=p.parse_args()
if 'SIL OPEN FONT LICENSE Version 1.1' not in a.license.read_text():raise SystemExit('Expected provided OFL notice')
f=TTFont(a.font,recalcTimestamp=False);opt=subset.Options();opt.name_IDs=['*'];opt.name_legacy=True;opt.name_languages=['*'];opt.notdef_glyph=True;opt.notdef_outline=True
s=subset.Subsetter(options=opt);s.populate(text='0123456789:AMP ');s.subset(f)
# Renamed derivative family and PostScript names; keep copyright and license metadata intact.
names=f['name'];family='Katakage Clock '+a.face;style='Regular';new={1:family,2:style,3:family+' v1',4:family+' '+style,6:('KatakageClock'+a.face+'-Regular'),16:family,17:style,21:family,22:style}
for rec in names.names:
 if rec.nameID in new:rec.string=new[rec.nameID].encode(rec.getEncoding())
a.out.mkdir(exist_ok=True,parents=True);target=a.out/(a.face+'.ttf');f.save(target);shutil.copyfile(a.license,a.out/(a.face+'-OFL.txt'));print(a.face,hashlib.sha256(a.font.read_bytes()).hexdigest(),target.stat().st_size)
