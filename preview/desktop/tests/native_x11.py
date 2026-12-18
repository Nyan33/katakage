"""Run the actual Slint/Winit app on a new authenticated, TCP-disabled Xvfb display.
Usage: python3 native_x11.py /absolute/path/katakage-desktop /usr/bin/Xvfb [output-dir]
Run from the repository root. Never points at the user's current display.
"""
import ctypes as C
import os, pathlib, re, secrets, subprocess, sys, tempfile, time
from PIL import ImageGrab

app_path, xvfb = (str(pathlib.Path(s).resolve()) for s in sys.argv[1:3])
dest = pathlib.Path(sys.argv[3] if len(sys.argv)>3 else 'out/shell-native'); dest.mkdir(exist_ok=True, parents=True)
def until(fn, msg, timeout=16):
    start=time.monotonic()
    while time.monotonic()-start<timeout:
        v=fn()
        if v:return v
        time.sleep(.06)
    raise RuntimeError(msg)
with tempfile.TemporaryDirectory(prefix='katakage-x11-') as name:
    tmp=pathlib.Path(name); auth=tmp/'Xauthority';auth.touch(mode=0o600);runtime=tmp/'runtime';runtime.mkdir(mode=0o700)
    n=next(n for n in range(160,280) if not pathlib.Path(f'/tmp/.X{n}-lock').exists() and not pathlib.Path(f'/tmp/.X11-unix/X{n}').exists())
    disp=f':{n}'; env=dict(os.environ,DISPLAY=disp,XAUTHORITY=str(auth),XDG_RUNTIME_DIR=str(runtime),XDG_CONFIG_HOME=str(tmp/'config'),XDG_DATA_HOME=str(tmp/'data'));env.pop('WAYLAND_DISPLAY',None)
    subprocess.run(['xauth','-f',str(auth),'add',disp,'.',secrets.token_hex(16)],env=env,check=True)
    with (tmp/'server.log').open('w') as xl,(tmp/'app.log').open('w') as al:
        server=subprocess.Popen([xvfb,disp,'-screen','0','1440x1000x24','-auth',str(auth),'-nolisten','tcp'],env=env,stdout=xl,stderr=xl);app=None
        try:
            def tree():return subprocess.run(['xwininfo','-root','-tree'],env=env,capture_output=True,text=True).stdout
            until(lambda:'Root window' in tree(),'own Xvfb display did not start')
            env["KATAKAGE_PROFILE"]=str(tmp/"isolated-profile")
            app=subprocess.Popen([app_path],env=env,stdout=al,stderr=al)
            def find(t):
                row=next((x for x in tree().splitlines() if t in x),'');m=re.search(r'0x[0-9a-fA-F]+',row);return int(m[0],16) if m else None
            win=until(lambda:find('New tab | Katakage'),'no new-tab window')
            os.environ['XAUTHORITY']=str(auth);lib=C.CDLL('libX11.so.6');xt=C.CDLL('libXtst.so.6');D=C.c_void_p;U=C.c_ulong;I=C.c_int
            def sig(l,n,args,result):f=getattr(l,n);f.argtypes=args;f.restype=result;return f
            d=sig(lib,'XOpenDisplay',[C.c_char_p],D)(disp.encode());assert d
            top=sig(lib,'XDefaultRootWindow',[D],U)(d);sync=sig(lib,'XSync',[D,I],I);resize=sig(lib,'XResizeWindow',[D,U,C.c_uint,C.c_uint],I)
            sig(lib,'XSetInputFocus',[D,U,I,U],I)(d,win,1,0);sync(d,0)
            move=sig(xt,'XTestFakeMotionEvent',[D,I,I,I,U],I);button=sig(xt,'XTestFakeButtonEvent',[D,C.c_uint,I,U],I);key=sig(xt,'XTestFakeKeyEvent',[D,C.c_uint,I,U],I);code=sig(lib,'XKeysymToKeycode',[D,U],C.c_ubyte);translate=sig(lib,'XTranslateCoordinates',[D,U,U,I,I,C.POINTER(I),C.POINTER(I),C.POINTER(U)],I)
            def pos():
                x=I();y=I();child=U();translate(d,win,top,0,0,C.byref(x),C.byref(y),C.byref(child));return x.value,y.value
            def click(x,y):
                xx,yy=pos();move(d,-1,xx+x,yy+y,0);button(d,1,1,0);button(d,1,0,0);sync(d,0);time.sleep(.12)
            def typekey(ks,mods=()):
                for m in mods:key(d,code(d,m),1,0)
                key(d,code(d,ks),1,0);key(d,code(d,ks),0,0)
                for m in reversed(mods):key(d,code(d,m),0,0)
                sync(d,0);time.sleep(.014)
            def shot(n,w,h):
                time.sleep(.2);x,y=pos();ImageGrab.grab(bbox=(x,y,x+w,y+h),xdisplay=disp).convert('RGB').save(dest/n,optimize=True)
            resize(d,win,1080,720);sync(d,0);shot('minimal-linux-x11.png',1080,720)
            for char in 'index.html':typekey(ord(char))
            typekey(0xff0d);until(lambda:find('Lightwell / Field Notes | Katakage'),'early typed address did not navigate on X11');shot('fixture-linux-x11.png',1080,720)
            click(81,28);until(lambda:find('New tab | Katakage'),'Back did not restore new tab')
            typekey(ord('t'),(0xffe3,));
            for char in 'study.html':typekey(ord(char))
            typekey(0xff0d);until(lambda:find('Study / Field Notes | Katakage'),'Ctrl+T did not focus new address field')
            resize(d,win,390,520);sync(d,0);shot('narrow-linux-x11.png',390,520)
            print('PASS: native Linux X11, actual Slint/Winit window; first typed local address, Back click, Ctrl+T + second address, 1080/390px frames. No desktop or real account accessed.')
        except Exception:
            xl.flush();al.flush();print((tmp/'server.log').read_text()[-2100:]);print((tmp/'app.log').read_text()[-2200:]);raise
        finally:
            if app is not None: app.terminate();app.wait(timeout=5)
            server.terminate();server.wait(timeout=5)
