"""Original procedural illustration. Writes a small portable pixmap; no external assets."""
from pathlib import Path
w,h=160,43
colors=[(231,212,175),(215,184,147),(123,86,79),(62,49,54),(160,117,108),(241,225,199),(92,67,70)]
v=[]
for y in range(h):
    for x in range(w):
        i=0 if y<23 else 1
        if y>27 and ((x-2*y)%43<14): i=4
        if y<31 and x<113:
            local=(x+10)%38
            curve=11-(((local-18)/16)**2)*7
            if y<curve or local<3 or local>33: i=2
            if y<curve-3 or local<1: i=3
            if local in (3,4) and y>=curve: i=1
        if 110 < x < 128 and y < 29: i=2 if x<121 else 4
        if y>=30 and x > 107+(y-30)*1.8: i=5
        if y>36 and (x+y)%90==0: i=4
        v.append(' '.join(map(str,colors[i])))
Path('fixtures/lightwell.ppm').write_text(f'P3\n{w} {h}\n255\n'+'\n'.join(v)+'\n')
