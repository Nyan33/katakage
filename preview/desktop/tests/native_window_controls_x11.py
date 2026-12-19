"""Hosted acceptance only: genuine pointer gestures in our own authenticated,
TCP-disabled Xvfb with a real Openbox WM. Never uses the caller's display."""
from __future__ import annotations
import ctypes as C
import json
import os
from pathlib import Path
import re
import secrets
import subprocess as sp
import sys
import tempfile
import time

def wait(check, why, timeout=9):
    end=time.monotonic()+timeout
    while time.monotonic()<end:
        v=check()
        if v:
            return v
        time.sleep(.08)
    raise RuntimeError(why)

def main():
    binary=Path(sys.argv[1]).resolve(strict=True)
    out=Path(sys.argv[2]).resolve()
    out.mkdir(parents=True,exist_ok=True)
    assert not list(out.iterdir()), "fresh result directory required"
    with tempfile.TemporaryDirectory(prefix="katakage-own-titlebar-") as raw:
        tmp=Path(raw);auth=tmp/"Xauthority";auth.touch(mode=0o600);runtime=tmp/"runtime";runtime.mkdir(mode=0o700)
        num=next(i for i in range(181,291) if not Path(f"/tmp/.X{i}-lock").exists() and not Path(f"/tmp/.X11-unix/X{i}").exists())
        display=f":{num}"
        env={**os.environ,"DISPLAY":display,"XAUTHORITY":str(auth),"HOME":raw,"XDG_RUNTIME_DIR":str(runtime),
             "XDG_CONFIG_HOME":str(tmp/"config"),"XDG_DATA_HOME":str(tmp/"data")}
        for key in ["WAYLAND_DISPLAY","DBUS_SESSION_BUS_ADDRESS","SESSION_MANAGER"]:env.pop(key,None)
        sp.run(["xauth","-f",str(auth),"add",display,".",secrets.token_hex(16)],env=env,check=True)
        children=[]
        def proc(args, log=sp.DEVNULL):
            p=sp.Popen([str(x) for x in args],cwd=raw,env=env,stdin=sp.DEVNULL,stdout=log,stderr=log)
            children.append(p);return p
        def read(*args):
            return sp.run(list(args),env=env,cwd=raw,capture_output=True,text=True,timeout=4).stdout
        try:
            server=proc(["Xvfb",display,"-screen","0","1450x1000x24","-auth",str(auth),"-nolisten","tcp"])
            wait(lambda:server.poll() is None and "Root window" in read("xwininfo","-root","-tree"),"private X server unavailable")
            wm=proc(["openbox","--sm-disable"])
            wait(lambda:wm.poll() is None and "window id #" in read("xprop","-root","_NET_SUPPORTING_WM_CHECK"),"no private real window manager")
            ownlog=(tmp/"own-browser.log").open("w")
            child=proc([binary,"--native-window-controls-driver",out],ownlog)
            wait(lambda:(out/"ready.json").is_file() and child.poll() is None,"browser did not show a single undecorated fixture")
            ready=json.loads((out/"ready.json").read_text()); assert ready["pid"]==child.pid and ready["undecorated"]
            title="Window controls fixture | Katakage"
            rows=[r for r in read("xwininfo","-root","-tree").splitlines() if f'"{title}"' in r]
            assert len(rows)==1
            win=re.search(r"0x[0-9a-fA-F]+",rows[0]).group()
            def owner():
                return (server.poll() is None and wm.poll() is None and child.poll() is None
                    and re.search(r"=\s*"+str(child.pid)+r"\s*$",read("xprop","-id",win,"_NET_WM_PID")) is not None)
            assert owner()
            def rect():
                assert owner();s=read("xwininfo","-id",win)
                return tuple(int(re.search(r"^\s*"+name+r":\s*(-?\d+)",s,re.M)[1])
                    for name in ["Absolute upper-left X","Absolute upper-left Y","Width","Height"])
            # Xlib loads Xauthority from this process environment. The display is
            # dedicated to these two known children; never use getenv("DISPLAY").
            os.environ["XAUTHORITY"]=str(auth)
            lib=C.CDLL("libX11.so.6");xt=C.CDLL("libXtst.so.6");D=C.c_void_p;I=C.c_int;U=C.c_ulong
            def sig(l,n,args,result):
                f=getattr(l,n);f.argtypes=args;f.restype=result;return f
            d=sig(lib,"XOpenDisplay",[C.c_char_p],D)(display.encode());assert d
            sync=sig(lib,"XSync",[D,I],I);motion=sig(xt,"XTestFakeMotionEvent",[D,I,I,I,U],I);button=sig(xt,"XTestFakeButtonEvent",[D,C.c_uint,I,U],I)
            def drag(x,y,dx,dy):
                assert owner();motion(d,-1,x,y,0);sync(d,0);time.sleep(.12)
                button(d,1,1,0);sync(d,0);time.sleep(.18)
                for k in range(1,7):
                    motion(d,-1,x+dx*k//6,y+dy*k//6,0);sync(d,0);time.sleep(.05)
                button(d,1,0,0);sync(d,0)
            def click(x,y):
                assert owner();motion(d,-1,x,y,0);sync(d,0);time.sleep(.08)
                button(d,1,1,0);sync(d,0);button(d,1,0,0);sync(d,0)
            def settled():
                # Openbox sends several ConfigureNotify events for one native
                # drag. Do not start the next edge press at an intermediate position.
                for _ in range(9):
                    p=rect();time.sleep(.12)
                    if rect()==p:
                        time.sleep(.15)
                        if rect()==p:return p
                raise RuntimeError("The owned window geometry did not settle")
            before=settled(); x,y,w,h=before
            drag(x+180,y+12,94,58)
            moved=wait(lambda:(r if (r:=rect())[0]-x>=55 and r[1]-y>=30 and r[2:]==before[2:] else None),
                      "real title-bar drag did not move the OS window")
            moved=settled(); x,y,w,h=moved
            print("Owned geometry before and after title drag:",before,moved,"scale",ready["frame"]["scale"],flush=True)
            drag(x+w-2,y+h-2,55,43)
            bigger=wait(lambda:(r if (r:=rect())[2]>=w+25 and r[3]>=h+20 else None),"real bottom-right drag did not resize the OS window")
            bigger=settled(); x,y,w,h=bigger
            click(x+w-48,y+12)
            def maximized():
                states=read("xprop","-id",win,"_NET_WM_STATE")
                return "_NET_WM_STATE_MAXIMIZED_VERT" in states and "_NET_WM_STATE_MAXIMIZED_HORZ" in states
            wait(maximized,"actual maximize click did not maximize")
            full=rect();click(full[0]+full[2]-48,full[1]+12)
            wait(lambda:not maximized() and all(abs(a-b)<=3 for a,b in zip(rect(),bigger)),"actual restore click did not restore geometry")
            end=rect();click(end[0]+end[2]-20,end[1]+12)
            assert child.wait(timeout=6)==0
            closed=json.loads((out/"closed.json").read_text());assert closed["pid"]==child.pid and closed["saved"] and closed["closed"]
            (out/"gesture-receipt.json").write_text(json.dumps({"host":"private Xvfb/Openbox","title_drag":True,"edge_resize":True,
                "maximize_restore":True,"close_saved":True,"before":before,"moved":moved,"resized":bigger,"maximized":full}),encoding="utf-8")
            print("PASS private real X11 WM: title-bar drag moved the window, border drag resized it, actual triangle clicks maximized/restored/closed the same fixture.")
        except Exception:
            if "rect" in locals() and owner():
                print("Owned OS rectangle and constraints:",rect(),read("xprop","-id",win,"WM_NORMAL_HINTS","_NET_WM_ALLOWED_ACTIONS","_NET_FRAME_EXTENTS")[-1200:],file=sys.stderr)
            log=tmp/"own-browser.log"
            if log.is_file():
                print("Owned fixture log:",log.read_text(errors="replace")[-2600:], file=sys.stderr)
            raise
        finally:
            for p in reversed(children):
                if p.poll() is None:
                    p.terminate()
                    try:p.wait(timeout=3)
                    except sp.TimeoutExpired:p.kill();p.wait(timeout=3)
if __name__=="__main__":main()
