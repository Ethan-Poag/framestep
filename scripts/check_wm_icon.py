#!/usr/bin/env python3
"""Start an app under the current X display and report the window title and _NET_WM_ICON sizes.
Usage (inside xvfb-run): check_wm_icon.py <command...>"""
import ctypes, ctypes.util, subprocess, sys, time
x = ctypes.CDLL(ctypes.util.find_library("X11"))
x.XOpenDisplay.restype = ctypes.c_void_p
x.XOpenDisplay.argtypes = [ctypes.c_char_p]
x.XDefaultRootWindow.restype = ctypes.c_ulong
x.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
x.XInternAtom.restype = ctypes.c_ulong
x.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
d = x.XOpenDisplay(None)
app = subprocess.Popen(sys.argv[1:], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
time.sleep(6)
root = x.XDefaultRootWindow(d)
kids = ctypes.POINTER(ctypes.c_ulong)(); n = ctypes.c_uint(); r = ctypes.c_ulong(); p = ctypes.c_ulong()
x.XQueryTree.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.POINTER(ctypes.c_ulong)), ctypes.POINTER(ctypes.c_uint)]
x.XQueryTree(d, root, ctypes.byref(r), ctypes.byref(p), ctypes.byref(kids), ctypes.byref(n))
x.XGetWindowProperty.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_long, ctypes.c_long, ctypes.c_int, ctypes.c_ulong, ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.POINTER(ctypes.c_ubyte))]
def prop(w, name):
    t = ctypes.c_ulong(); f = ctypes.c_int(); cnt = ctypes.c_ulong(); after = ctypes.c_ulong(); data = ctypes.POINTER(ctypes.c_ubyte)()
    x.XGetWindowProperty(d, w, x.XInternAtom(d, name.encode(), 0), 0, 1 << 24, 0, 0, ctypes.byref(t), ctypes.byref(f), ctypes.byref(cnt), ctypes.byref(after), ctypes.byref(data))
    return f.value, cnt.value, data
found = False
for i in range(n.value):
    f, cnt, data = prop(kids[i], "_NET_WM_ICON")
    if cnt:
        longs = ctypes.cast(data, ctypes.POINTER(ctypes.c_ulong))
        sizes, pos = [], 0
        while pos + 2 <= cnt:
            w, h = longs[pos], longs[pos + 1]; sizes.append(f"{w}x{h}"); pos += 2 + w * h
        f2, c2, d2 = prop(kids[i], "_NET_WM_NAME")
        title = bytes(d2[:c2]).decode(errors="replace") if c2 else "?"
        print(f"window title={title!r} _NET_WM_ICON sizes={sizes}"); found = True
if not found: print("no window with _NET_WM_ICON found")
app.terminate()
