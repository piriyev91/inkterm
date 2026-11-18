#!/usr/bin/env python3
"""Drives vttest to screen 2.14 (graphic rendition under DECSCNM) and relays its output to
this terminal, then waits (docs/m1/vttest-s2-sgr.png). Needs vttest (Homebrew)."""
import fcntl, os, pty, select, shutil, struct, sys, termios, time

VTTEST = shutil.which("vttest") or "/opt/homebrew/bin/vttest"
pid, fd = pty.fork()
if pid == 0:
    os.execv(VTTEST, [VTTEST])
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
out = sys.stdout.buffer
buf = b""


def pump(seconds):
    global buf
    end = time.time() + seconds
    while time.time() < end:
        r, _, _ = select.select([fd], [], [], 0.05)
        if r:
            try:
                data = os.read(fd, 65536)
            except OSError:
                return
            out.write(data)
            out.flush()
            buf += data


pump(1.0)
os.write(fd, b"2\r")
# Screens 2.01 .. 2.13 each end with "Push <RETURN>"; stop at 2.14.
for screen in range(13):
    buf = b""
    while b"RETURN" not in buf:
        pump(0.2)
    pump(0.3)
    os.write(fd, b"\r")
buf = b""
while b"RETURN" not in buf:
    pump(0.2)
pump(60)
