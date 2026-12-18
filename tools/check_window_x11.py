"""Tests the actual Linux/X11 preview in an EXCLUSIVE VIRTUAL DISPLAY; never run on a personal desktop.
Usage: python tools/check_window_x11.py /path/to/katakage-preview /path/to/katakage /path/to/Xvfb [output-dir]
Optional QA dependencies: xauth, xwininfo, libX11, libXtst, Pillow with xcb.
"""
import ctypes as C, os, pathlib, re, secrets, subprocess as S, sys, tempfile, time
from PIL import Image, ImageGrab, ImageChops
viewer,cli,xvfb=map(lambda s:str(pathlib.Path(s).resolve()),sys.argv[1:4])
out=pathlib.Path(sys.argv[4] if len(sys.argv)>4 else 'out');out.mkdir(exist_ok=True,parents=True)
fixture=pathlib.Path('fixtures/index.html').resolve()
def until(f,detail):
    deadline=time.monotonic()+12
    while time.monotonic()<deadline:
        val=f()
        if val:return val
        time.sleep(.08)
    raise RuntimeError(detail)
with tempfile.TemporaryDirectory() as td:
    tmp=pathlib.Path(td)
    n=next(n for n in range(160,280) if not pathlib.Path(f'/tmp/.X{n}-lock').exists() and not pathlib.Path(f'/tmp/.X11-unix/X{n}').exists())
    disp=f':{n}';auth=tmp/'Xauthority';auth.touch(mode=0o600);env=dict(os.environ,DISPLAY=disp,XAUTHORITY=str(auth))
    S.run(['xauth','-f',str(auth),'add',disp,'.',secrets.token_hex(16)],env=env,check=True)
    with (tmp/'xlog').open('w') as xl,(tmp/'app-log').open('w') as al:
        server=S.Popen([xvfb,disp,'-screen','0','1280x800x24','-auth',str(auth),'-nolisten','tcp'],env=env,stdout=xl,stderr=xl)
        app=None
        try:
            def tree():
                return S.run(['xwininfo','-root','-tree'],env=env,capture_output=True,text=True).stdout
            until(lambda:'Root window' in tree(),'virtual display did not start')
            app=S.Popen([viewer,str(fixture)],env=env,stdout=al,stderr=al)
            def window(title):
                matches=[l for l in tree().splitlines() if title in l]
                return int(re.search(r'0x[0-9a-fA-F]+',matches[0])[0],16) if matches else None
            win=until(lambda:window('Lightwell / Field Notes | Katakage'),'no preview window')
            # Only connect inside our private Xvfb; no use of desktop/global input.
            old_auth=os.environ.get('XAUTHORITY');os.environ['XAUTHORITY']=str(auth)
            lib=C.CDLL('libX11.so.6');xt=C.CDLL('libXtst.so.6');D=C.c_void_p;U=C.c_ulong;I=C.c_int
            def sig(l,n,args,result):
                fn=getattr(l,n);fn.argtypes=args;fn.restype=result;return fn
            op=sig(lib,'XOpenDisplay',[C.c_char_p],D);d=op(disp.encode());assert d
            resize=sig(lib,'XResizeWindow',[D,U,C.c_uint,C.c_uint],I)
            move=sig(xt,'XTestFakeMotionEvent',[D,I,I,I,U],I);button=sig(xt,'XTestFakeButtonEvent',[D,C.c_uint,I,U],I)
            key=sig(xt,'XTestFakeKeyEvent',[D,C.c_uint,I,U],I);keycode=sig(lib,'XKeysymToKeycode',[D,U],C.c_ubyte);sync=sig(lib,'XSync',[D,I],I)
            translate=sig(lib,'XTranslateCoordinates',[D,U,U,I,I,C.POINTER(I),C.POINTER(I),C.POINTER(U)],I)
            rootwin=sig(lib,'XDefaultRootWindow',[D],U)(d);setfocus=sig(lib,'XSetInputFocus',[D,U,I,U],I)
            def origin():
                x=I();y=I();child=U();translate(d,win,rootwin,0,0,C.byref(x),C.byref(y),C.byref(child));return x.value,y.value
            def check(w,h,name):
                image=tmp/'expected.png';mp=tmp/'links.tsv'
                S.run([cli,str(fixture),'--width',str(w),'--height',str(h),'--out',str(image),'--map',str(mp)],check=True)
                expected=Image.open(image).convert('RGB')
                x,y=origin()
                def match():
                    shot=ImageGrab.grab(bbox=(x,y,x+w,y+h),xdisplay=disp).convert('RGB')
                    if ImageChops.difference(shot,expected).getbbox() is None:return shot
                shot=until(match,'the on-screen framebuffer differs from the engine PNG');shot.save(out/f'{name}.png',optimize=True)
                row=next(l for l in mp.read_text().splitlines() if l.startswith('link\t')).split('\t');return (x+int(row[1])+2,y+int(row[2])+2)
            check(900,620,'Katakage-native-wide');resize(d,win,320,620);sync(d,0);x,y=check(320,620,'Katakage-native-narrow')
            setfocus(d,win,1,0);move(d,-1,x,y,0);button(d,1,1,0);sync(d,0);time.sleep(.12);button(d,1,0,0);sync(d,0)
            until(lambda:window('Study / Field Notes | Katakage'),'real click did not navigate')
            kc=keycode(d,0xff08) # BackSpace
            key(d,kc,1,0);sync(d,0);time.sleep(.12);key(d,kc,0,0);sync(d,0)
            until(lambda:window('Lightwell / Field Notes | Katakage'),'real Backspace did not navigate back')
            print('PASS: native X11 pixels match CLI at 900 and 320 px; real pointer navigated; Backspace restored the original document.')
        except Exception:
            xl.flush();al.flush();print((tmp/'xlog').read_text()[-2500:]);print((tmp/'app-log').read_text()[-2500:]);raise
        finally:
            if app is not None: app.terminate();app.wait(timeout=5)
            server.terminate();server.wait(timeout=5)

