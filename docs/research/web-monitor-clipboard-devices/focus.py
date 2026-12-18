# give keyboard focus to the newest top-level window on the display (no window manager runs here)
import ctypes, sys
X = ctypes.CDLL("libX11.so.6")
X.XOpenDisplay.restype = ctypes.c_void_p
d = ctypes.c_void_p(X.XOpenDisplay(None))
X.XDefaultRootWindow.argtypes = [ctypes.c_void_p]; X.XDefaultRootWindow.restype = ctypes.c_ulong
root = X.XDefaultRootWindow(d)
r = ctypes.c_ulong(); p = ctypes.c_ulong(); ch = ctypes.POINTER(ctypes.c_ulong)(); n = ctypes.c_uint()
X.XQueryTree(d, ctypes.c_ulong(root), ctypes.byref(r), ctypes.byref(p), ctypes.byref(ch), ctypes.byref(n))
class A(ctypes.Structure):
    _fields_ = [("x", ctypes.c_int), ("y", ctypes.c_int), ("w", ctypes.c_int), ("h", ctypes.c_int), ("bw", ctypes.c_int), ("depth", ctypes.c_int), ("visual", ctypes.c_void_p), ("root", ctypes.c_ulong), ("cls", ctypes.c_int), ("bit_gravity", ctypes.c_int), ("win_gravity", ctypes.c_int), ("backing_store", ctypes.c_int), ("backing_planes", ctypes.c_ulong), ("backing_pixel", ctypes.c_ulong), ("save_under", ctypes.c_int), ("colormap", ctypes.c_ulong), ("map_installed", ctypes.c_int), ("map_state", ctypes.c_int), ("pad", ctypes.c_char * 64)]
done = 0
for i in range(n.value - 1, -1, -1):
    a = A(); X.XGetWindowAttributes(d, ctypes.c_ulong(ch[i]), ctypes.byref(a))
    if a.map_state == 2 and a.w > 50:
        X.XSetInputFocus(d, ctypes.c_ulong(ch[i]), 1, 0); done = 1; print("focused", hex(ch[i]), a.w, a.h); break
X.XSync(d, 0)
sys.exit(0 if done else 1)
