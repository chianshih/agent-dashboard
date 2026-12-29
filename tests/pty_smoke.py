"""Exercise the installed CLI without submitting a prompt or accepting trust."""
import os
import pty
import select
import signal
import subprocess
import time

print(subprocess.check_output(["claude", "--version"], text=True).strip())
pid, fd = pty.fork()
if pid == 0:
    os.environ["TERM"] = "xterm-256color"
    os.execlp("claude", "claude")
try:
    import termios
    termios.tcsetwinsize(fd, (32, 110))
    buf = bytearray()
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline and len(buf) < 200000:
        if select.select([fd], [], [], 0.5)[0]:
            buf.extend(os.read(fd, 8192))
            if b"Claude" in buf or b"trust" in buf:
                break
    assert b"Claude" in buf or b"trust" in buf, "No CLI banner detected"
    termios.tcsetwinsize(fd, (28, 90))
    print("PTY received CLI output and accepted resize")
finally:
    os.kill(pid, signal.SIGKILL)
    os.waitpid(pid, 0)
    os.close(fd)
