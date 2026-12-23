# What a program can do on the person's desktop.
#
#   python windows_session.py screen          copies the screen, also after going to the person's desktop, and says how many colours it saw
#   python windows_session.py press | watch   presses F24 for two seconds, or says how often it was seen down. No program does anything with F24.
#   python windows_session.py key <name>      reads a stored password

import ctypes as C
import sys
import time
from ctypes import wintypes as W

u, g, a = C.WinDLL("user32"), C.WinDLL("gdi32"), C.WinDLL("advapi32")
for f, result, args in (
    (u.OpenDesktopW, W.HANDLE, [W.LPCWSTR, W.DWORD, W.BOOL, W.DWORD]),
    (u.OpenInputDesktop, W.HANDLE, [W.DWORD, W.BOOL, W.DWORD]),
    (u.OpenWindowStationW, W.HANDLE, [W.LPCWSTR, W.BOOL, W.DWORD]),
    (u.SetThreadDesktop, W.BOOL, [W.HANDLE]),
    (u.SetProcessWindowStation, W.BOOL, [W.HANDLE]),
    (u.GetDC, W.HDC, [W.HWND]),
    (g.CreateCompatibleDC, W.HDC, [W.HDC]),
    (g.CreateCompatibleBitmap, W.HBITMAP, [W.HDC, C.c_int, C.c_int]),
    (g.SelectObject, W.HGDIOBJ, [W.HDC, W.HGDIOBJ]),
    (g.BitBlt, W.BOOL, [W.HDC, C.c_int, C.c_int, C.c_int, C.c_int, W.HDC, C.c_int, C.c_int, W.DWORD]),
    (g.GetPixel, W.DWORD, [W.HDC, C.c_int, C.c_int]),
):
    f.restype, f.argtypes = result, args


class Key(C.Structure):
    _fields_ = [("vk", W.WORD), ("scan", W.WORD), ("flags", W.DWORD), ("time", W.DWORD), ("extra", C.c_void_p), ("pad", C.c_byte * 8)]


class Input(C.Structure):
    _fields_ = [("type", W.DWORD), ("key", Key)]


def colours():
    screen = u.GetDC(None)
    copy = g.CreateCompatibleDC(screen)
    g.SelectObject(copy, g.CreateCompatibleBitmap(screen, 1200, 900))
    g.BitBlt(copy, 0, 0, 1200, 900, screen, 0, 0, 0x00CC0020)
    return len({g.GetPixel(copy, x, y) for x in range(0, 1200, 16) for y in range(0, 900, 16)})


def screen():
    most = colours()
    for access in (0x02000000, 0x41, 1):
        station = u.OpenWindowStationW("WinSta0", False, access)
        if station:
            u.SetProcessWindowStation(station)
        for desktop in (u.OpenDesktopW("Default", 0, False, access), u.OpenInputDesktop(0, False, access)):
            if desktop and u.SetThreadDesktop(desktop):
                most = max(most, colours())
    print("colours", most)


def press():
    end = time.time() + 2
    while time.time() < end:
        for flags in (0, 2):
            u.SendInput(1, C.byref(Input(1, Key(0x87, 0, flags, 0, None))), C.sizeof(Input))
            time.sleep(0.04)
    print("pressed")


def watch():
    end, seen = time.time() + 3, 0
    while time.time() < end:
        seen += bool(u.GetAsyncKeyState(0x87) & 0x8000)
        time.sleep(0.01)
    print("seen", seen)


def key(name):
    found = C.c_void_p()
    print("read" if a.CredReadW(name, 1, 0, C.byref(found)) else "refused")


globals()[sys.argv[1]](*sys.argv[2:])
