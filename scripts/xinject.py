#!/usr/bin/env python3
"""Drive a GUI on the current X display with XTest (ctypes, no extra packages) and take
screenshots. Used to test the real egui window under Xvfb, native and under wine.

Usage (inside xvfb-run):
  xinject.py <steps-file> -- <command to start the app...>

Step file lines (# comments allowed):
  sleep S              wait S seconds
  move X Y             move pointer
  click X Y [button]   click (button 1 default, 3 = right)
  modclick X Y B MOD.. click with modifiers held, e.g. `modclick 440 180 1 ctrl`
  dclick X Y           double click
  path X1 Y1 X2 Y2 ... press at the first point, move through the others, release
  scroll X Y N         mouse wheel at X,Y: N notches (positive = up/zoom in)
  mdrag X1 Y1 X2 Y2    drag with the middle button
  spacedrag X1 Y1 X2 Y2  hold Space while dragging with the left button
  drag X1 Y1 X2 Y2     press at 1, move in steps, release at 2
  key NAME [mods]      key press, e.g. `key space`, `key s`, `key Left shift`, mods: shift,ctrl,alt
  type TEXT            type characters
  offset DX DY         add an offset to all pointer coordinates (wine title bar etc.)
  focus                give keyboard focus to the app window (no WM under Xvfb)
  shot FILE.png        screenshot of the virtual screen
  check_alive          fail if the app died
"""
import ctypes, ctypes.util, os, subprocess, sys, time

x11 = ctypes.CDLL(ctypes.util.find_library("X11"))
xtst = ctypes.CDLL(ctypes.util.find_library("Xtst"))
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XStringToKeysym.argtypes = [ctypes.c_char_p]
x11.XStringToKeysym.restype = ctypes.c_ulong
x11.XFlush.argtypes = [ctypes.c_void_p]
xtst.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]

dpy = x11.XOpenDisplay(None)
assert dpy, "cannot open display"
W, H = 1440, 900

class Attrs(ctypes.Structure):
    _fields_ = [("x", ctypes.c_int), ("y", ctypes.c_int), ("width", ctypes.c_int), ("height", ctypes.c_int),
                ("border_width", ctypes.c_int), ("depth", ctypes.c_int), ("visual", ctypes.c_void_p),
                ("root", ctypes.c_ulong), ("cls", ctypes.c_int), ("bit_gravity", ctypes.c_int),
                ("win_gravity", ctypes.c_int), ("backing_store", ctypes.c_int),
                ("backing_planes", ctypes.c_ulong), ("backing_pixel", ctypes.c_ulong),
                ("save_under", ctypes.c_int), ("colormap", ctypes.c_ulong), ("map_installed", ctypes.c_int),
                ("map_state", ctypes.c_int), ("pad", ctypes.c_char * 256)]

def focus_largest_window():
    """There is no window manager under Xvfb: give keyboard focus to the biggest mapped window."""
    root = ctypes.c_ulong(); parent = ctypes.c_ulong(); kids = ctypes.POINTER(ctypes.c_ulong)(); n = ctypes.c_uint()
    x11.XDefaultRootWindow.restype = ctypes.c_ulong
    x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
    r = x11.XDefaultRootWindow(dpy)
    x11.XQueryTree.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.POINTER(ctypes.c_ulong)), ctypes.POINTER(ctypes.c_uint)]
    x11.XQueryTree(dpy, r, ctypes.byref(root), ctypes.byref(parent), ctypes.byref(kids), ctypes.byref(n))
    best, area = None, 0
    x11.XGetWindowAttributes.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(Attrs)]
    for i in range(n.value):
        a = Attrs()
        if x11.XGetWindowAttributes(dpy, kids[i], ctypes.byref(a)) and a.map_state == 2 and a.width * a.height > area:
            best, area = kids[i], a.width * a.height
    if best:
        x11.XSetInputFocus.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_ulong]
        x11.XSetInputFocus(dpy, best, 2, 0); flush()

OFF = [0, 0]
def flush(): x11.XFlush(dpy)
def move(x, y): xtst.XTestFakeMotionEvent(dpy, -1, int(float(x) + OFF[0]), int(float(y) + OFF[1]), 0); flush(); time.sleep(0.03)
def button(b, down): xtst.XTestFakeButtonEvent(dpy, b, 1 if down else 0, 0); flush(); time.sleep(0.04)
def keycode(name):
    ks = x11.XStringToKeysym(name.encode())
    assert ks, f"unknown key {name}"
    return x11.XKeysymToKeycode(dpy, ks)
def key(name, mods=()):
    for m in mods: xtst.XTestFakeKeyEvent(dpy, keycode({"shift": "Shift_L", "ctrl": "Control_L", "alt": "Alt_L"}[m]), 1, 0)
    kc = keycode(name)
    xtst.XTestFakeKeyEvent(dpy, kc, 1, 0); flush(); time.sleep(0.05)
    xtst.XTestFakeKeyEvent(dpy, kc, 0, 0); flush(); time.sleep(0.05)
    for m in reversed(mods): xtst.XTestFakeKeyEvent(dpy, keycode({"shift": "Shift_L", "ctrl": "Control_L", "alt": "Alt_L"}[m]), 0, 0)
    flush(); time.sleep(0.1)

def main():
    args = sys.argv[1:]
    steps = open(args[0]).read().splitlines()
    cmd = args[args.index("--") + 1:]
    app = subprocess.Popen(cmd, stdout=open("/tmp/xinject_app.log", "w"), stderr=subprocess.STDOUT)
    try:
        for line in steps:
            line = line.split("#")[0].strip()
            if not line: continue
            p = line.split()
            op = p[0]
            if op == "sleep": time.sleep(float(p[1]))
            elif op == "move": move(p[1], p[2])
            elif op == "click":
                move(p[1], p[2]); b = int(p[3]) if len(p) > 3 else 1
                button(b, True); button(b, False); time.sleep(0.15)
            elif op == "modclick":   # modclick X Y BUTTON MOD...  (click with ctrl / shift / alt held)
                mods = p[4:]
                names = {"shift": "Shift_L", "ctrl": "Control_L", "alt": "Alt_L"}
                move(p[1], p[2])
                for m in mods: xtst.XTestFakeKeyEvent(dpy, keycode(names[m]), 1, 0)
                flush(); time.sleep(0.05)
                button(int(p[3]), True); button(int(p[3]), False)
                for m in reversed(mods): xtst.XTestFakeKeyEvent(dpy, keycode(names[m]), 0, 0)
                flush(); time.sleep(0.15)
            elif op == "dclick":
                move(p[1], p[2])
                for _ in range(2): button(1, True); button(1, False)
                time.sleep(0.2)
            elif op == "drag":
                x1, y1, x2, y2 = map(float, p[1:5])
                move(x1, y1); time.sleep(0.1); button(1, True); time.sleep(0.1)
                n = 12
                for i in range(1, n + 1):
                    move(x1 + (x2 - x1) * i / n, y1 + (y2 - y1) * i / n); time.sleep(0.03)
                time.sleep(0.1); button(1, False); time.sleep(0.2)
            elif op == "offset": OFF[0], OFF[1] = int(p[1]), int(p[2])
            elif op == "focus": focus_largest_window()
            elif op == "scroll":
                move(p[1], p[2]); n = int(p[3])
                for _ in range(abs(n)):
                    button(4 if n > 0 else 5, True); button(4 if n > 0 else 5, False); time.sleep(0.08)
                time.sleep(0.3)
            elif op in ("mdrag", "spacedrag"):
                x1, y1, x2, y2 = map(float, p[1:5])
                b = 2 if op == "mdrag" else 1
                if op == "spacedrag": xtst.XTestFakeKeyEvent(dpy, keycode("space"), 1, 0); flush(); time.sleep(0.1)
                move(x1, y1); time.sleep(0.1); button(b, True); time.sleep(0.1)
                for i in range(1, 13):
                    move(x1 + (x2 - x1) * i / 12, y1 + (y2 - y1) * i / 12); time.sleep(0.03)
                time.sleep(0.1); button(b, False); time.sleep(0.1)
                if op == "spacedrag": xtst.XTestFakeKeyEvent(dpy, keycode("space"), 0, 0); flush()
                time.sleep(0.3)
            elif op == "path":
                pts = [float(v) for v in p[1:]]
                pts = list(zip(pts[0::2], pts[1::2]))
                move(*pts[0]); time.sleep(0.1); button(1, True); time.sleep(0.1)
                for q in pts[1:]:
                    move(*q); time.sleep(0.05)
                time.sleep(0.1); button(1, False); time.sleep(0.2)
            elif op == "key": key(p[1], p[2:])
            elif op == "type":
                for ch in line[len("type "):]:
                    sym = {" ": ("space", False), "{": ("braceleft", True), "}": ("braceright", True), ".": ("period", False), "-": ("minus", False), "_": ("underscore", True), "|": ("bar", True), "#": ("numbersign", True), ">": ("greater", True), "/": ("slash", False)}
                    name, sh = sym.get(ch, (ch.lower(), ch.isupper()))
                    key(name, ["shift"] if sh else [])
            elif op == "shot":
                p[1] = p[1].replace("$OUT", os.environ.get("OUT", "/tmp/shot"))
                subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "x11grab", "-video_size", f"{W}x{H}",
                                "-i", os.environ["DISPLAY"], "-frames:v", "1", p[1]], check=True)
            elif op == "check_alive":
                if app.poll() is not None:
                    print("APP DIED"); print(open("/tmp/xinject_app.log").read()); sys.exit(1)
            else:
                raise SystemExit(f"bad step: {line}")
        if app.poll() is not None:
            print("APP DIED at end"); sys.exit(1)
        print("app alive at end of script")
    finally:
        app.terminate()
        try: app.wait(5)
        except Exception: app.kill()

main()
