#!/usr/bin/env python3
"""Drags with a pointer of its own on a wlroots compositor, which a headless
one otherwise has none of.

    virtual-drag.py WIDTH HEIGHT X1 Y1 X2 Y2

WIDTH and HEIGHT are the whole layout's. Speaks the few messages of
wlr-virtual-pointer it needs, so it wants nothing installed. For
tools/linux-e2e.sh.
"""
import os
import socket
import struct
import sys
import time

MANAGER = "zwlr_virtual_pointer_manager_v1"
BTN_LEFT = 0x110
REGISTRY, CALLBACK, MANAGER_ID, POINTER = 2, 3, 4, 5

width, height, x1, y1, x2, y2 = map(int, sys.argv[1:7])
sock = socket.socket(socket.AF_UNIX)
sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], os.environ["WAYLAND_DISPLAY"]))


def send(obj, opcode, args=b""):
    sock.sendall(struct.pack("=II", obj, (8 + len(args)) << 16 | opcode) + args)


def string(text):
    raw = text.encode() + b"\0"
    return struct.pack("=I", len(raw)) + raw + b"\0" * (-len(raw) % 4)


def exactly(n):
    got = b""
    while len(got) < n:
        part = sock.recv(n - len(got))
        if not part:
            sys.exit("the compositor hung up")
        got += part
    return got


def until_done(wanted=None):
    """Reads to the callback's `done`; the registry name of `wanted`."""
    name = None
    while True:
        obj, word = struct.unpack("=II", exactly(8))
        body = exactly((word >> 16) - 8)
        if obj == 1 and word & 0xFFFF == 0:
            sys.exit(f"protocol error: {body!r}")
        if obj == REGISTRY and word & 0xFFFF == 0:
            number, length = struct.unpack("=II", body[:8])
            if body[8 : 8 + length - 1].decode() == wanted:
                name = number
        if obj == CALLBACK:
            return name


def now():
    return int(time.monotonic() * 1000) & 0xFFFFFFFF


def move(x, y):
    send(POINTER, 1, struct.pack("=IIIII", now(), x, y, width, height))
    send(POINTER, 4)
    time.sleep(0.2)


def button(down):
    send(POINTER, 2, struct.pack("=III", now(), BTN_LEFT, down))
    send(POINTER, 4)
    time.sleep(0.2)


send(1, 1, struct.pack("=I", REGISTRY))
send(1, 0, struct.pack("=I", CALLBACK))
name = until_done(MANAGER)
if name is None:
    sys.exit(f"no {MANAGER} here")
send(REGISTRY, 0, struct.pack("=I", name) + string(MANAGER) + struct.pack("=II", 1, MANAGER_ID))
send(MANAGER_ID, 0, struct.pack("=II", 0, POINTER))
# The client under it binds its pointer once the seat has one.
time.sleep(0.4)
move(x1 - 20, y1 - 20)
move(x1, y1)
button(1)
move((x1 + x2) // 2, (y1 + y2) // 2)
move(x2, y2)
button(0)
# Out of the pictures' way.
move(width - 10, height - 10)
