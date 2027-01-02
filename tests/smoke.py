"""Exercise the actual Rust process with Winc frames. Only silent WAVs are played."""
import argparse
import base64
import json
import os
from pathlib import Path
import queue
import threading
import shutil
import struct
import subprocess
import tempfile
import time
import wave

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_PLUGIN = ROOT / "plugins/audio-preview"


def fixture(path, seconds=2):
    pcm = bytes(int(44100 * seconds) * 2)
    with wave.open(str(path), "wb") as f:
        f.setparams((1, 2, 44100, 0, "NONE", ""))
        f.writeframes(pcm)


class Client:
    def __init__(self, proc):
        self.proc = proc
        self.buf = b""
        self.request = 0
        self.chunks = queue.Queue()
        threading.Thread(target=self.read_pipe, daemon=True).start()

    def read_pipe(self):
        # Windows select() cannot poll the plugin's stdout pipe.
        while True:
            chunk = os.read(self.proc.stdout.fileno(), 65536)
            self.chunks.put(chunk)
            if not chunk:
                return

    def send(self, method, tab=1, request=None, **params):
        message = dict(jsonrpc="2.0", method="winc/" + method,
                       params=dict(params, page="audio", tab=tab))
        if request is not None:
            message["id"] = request
        data = json.dumps(message, ensure_ascii=False).encode()
        self.proc.stdin.write(b"Content-Length: %d\r\n\r\n" % len(data) + data)
        self.proc.stdin.flush()

    def expect(self, method, tab=1, item=None, timeout=5, error=False):
        deadline = time.monotonic() + timeout

        def read():
            delay = max(0, deadline - time.monotonic())
            try:
                chunk = self.chunks.get(timeout=delay)
            except queue.Empty:
                raise TimeoutError((method, tab, item))
            assert chunk, "unexpected EOF from Rust"
            self.buf += chunk

        while True:
            while b"\r\n\r\n" not in self.buf:
                read()
            header, self.buf = self.buf.split(b"\r\n\r\n", 1)
            assert header.startswith(b"Content-Length:")
            n = int(header.split(b":")[1])
            assert n < 1048576
            while len(self.buf) < n:
                read()
            msg = json.loads(self.buf[:n])
            self.buf = self.buf[n:]
            if "id" in msg:
                if error:
                    assert msg["id"] == method and "error" in msg
                    return msg["error"]
                assert msg["id"] == method and "result" in msg, msg.get("error")
                return msg["result"]
            assert msg.get("method") in ("winc/render", "winc/redrawCanvas"), msg.get("method")
            if msg["method"] == "winc/render":
                assert method == "render", "playback must not replace the page layout"
            p = msg.get("params", {})
            if (isinstance(method, str) and msg.get("method") == "winc/" + method and p["tab"] == tab
                    and (item is None or p.get("id") == item)):
                return p

    def open(self, path, tab=1, remote=None, width=600):
        self.send("pageOpened", tab, path=str(path), remote=remote, width=width)
        return self.expect("render", tab, timeout=60)["nodes"]

    def frame(self, *events, tab=1, width=500, scale=2, initial=True, inline=False):
        self.request += 1
        w, h = int(width * scale), int(96 * scale)
        with tempfile.TemporaryDirectory(prefix="winc-view-") as folder:
            with (Path(folder) / "frame").open("w+b") as output:
                token = 1000 + self.request
                params = ({"format": "rgbaBase64"} if inline else
                          {"format": "rgbaFile", "target": {"token": token, "path": output.name, "remote": None}})
                self.send("canvasFrame", tab, self.request, id="bar", width=w, height=h,
                          scale=scale, initial=initial, events=events, **params)
                reply = self.expect(self.request, tab)
                if reply.get("unchanged"):
                    assert not initial and not output.read()
                    return None
                assert (reply["width"], reply["height"]) == (w, h)
                if inline:
                    image = base64.b64decode(reply["data"], validate=True)
                else:
                    assert reply["token"] == token and reply["bytes"] == w * h * 4
                    assert "data" not in reply
                    image = output.read()
                assert len(image) == w * h * 4
                return image


def key(value):
    return dict(type="key", key=value)


def point(action, x, y=48):
    return dict(type=action, x=x, y=y, button="left", buttons=[] if action == "up" else ["left"])


def click(x, y=48):
    return point("down", x, y), point("up", x, y)


def check_bar(nodes):
    root, = nodes
    canvas, = root["children"]
    assert root["grow"] and root["align"] == "center"
    assert canvas["type"] == "canvas" and canvas["id"] == "bar" and canvas["height"] == 96
    assert canvas["formats"] == ["rgbaFile", "rgbaBase64"]
    return canvas["label"]


# Inspect actual pixels at the default 500 x 96 point size and 2x scale.
def area(image, x1, y1, x2, y2):
    return b"".join(image[(row * 1000 + 2*x1)*4:(row * 1000 + 2*x2)*4]
                    for row in range(2*y1, 2*y2))


def progress(image):
    # Last blue pixel on the centre line, beyond the transport button.
    row = 96 * 1000 * 4
    return max(x / 2 for x in range(195, 700)
               if image[row + 4*x + 2] > max(220, image[row + 4*x] + 90))


def stable_except_time_and_fill(before, after):
    # For a mm:ss display, only the rail and the four digits can change.
    # Button, colon, slash, duration, outline and shadow must stay put.
    for region in [(0, 0, 500, 36), (0, 60, 500, 96), (0, 36, 105, 60),
                   (105, 36, 330, 42), (105, 54, 330, 60), (330, 36, 341, 60),
                   (358, 36, 362, 60), (380, 36, 500, 60)]:
        assert area(before, *region) == area(after, *region), ("layout shifted", region)
    assert before[3::4] == after[3::4], "pill silhouette changed"


def check_edges(client, tmp):
    short = tmp / "Retina 1.72.wav"
    fixture(short, 1.72)
    assert check_bar(client.open(short)).endswith("1.72s")
    start = client.frame()
    assert client.frame(inline=True) == start
    assert client.frame(initial=False) is None
    # On the 1.72 s fixture the old rail was 294 pt. Check the rendered
    # thumb's full travel and the mapping from pointer to playback position.
    end = client.frame(key("End"))
    assert progress(end) - progress(start) == 294 * 0.75
    assert client.frame(*click(112)) == start
    assert client.frame(*click(332.5)) == end
    assert client.frame(*click(350)) == end  # old rail, now the time readout
    assert client.frame(key("Home")) == start
    # The compact bar must reach the host unchanged in a full-width editor.
    # At 2x even a 507 pt canvas is over the inline message limit.
    for width in (507, 1024, 1600, 2560):
        wide = client.frame(width=width)
        stride = width * 2 * 4
        assert len(wide) == stride * 192
        offset = (width - 500) * 4
        center = b"".join(wide[row*stride+offset:row*stride+offset+4000] for row in range(192))
        assert center == start, ("bar changed on wide Retina canvas", width)
        assert client.frame(width=width, initial=False) is None
    # Hit testing must subtract the same leading transparent pixels.
    for width, scale in ((1600, 2), (1001, 1), (1025, 1.5)):
        dx = ((int(width * scale) - int(500 * scale)) // 2) / scale
        expected = client.frame(*click(170), scale=scale)
        client.frame(key("Home"))
        client.frame(*click(170 + dx), width=width, scale=scale)
        assert client.frame(scale=scale) == expected
        client.frame(point("down", dx + 170), point("move", dx + 302), point("up", dx + 302),
                     width=width, scale=scale)
        assert client.frame(scale=scale) == client.frame(*click(302), scale=scale)
        assert client.frame(key("Home")) == start
    assert client.frame(width=320, scale=1) == client.frame(width=320, scale=1, inline=True)
    assert client.frame(width=480, scale=1.5) == client.frame(width=480, scale=1.5, inline=True)

    def colors(x1, y1, x2, y2):
        pixels = area(start, x1, y1, x2, y2)
        return set(zip(pixels[::4], pixels[1::4], pixels[2::4], pixels[3::4]))

    button = (53, 116, 240, 255)
    progress_blue = (84, 138, 247, 255)
    white = (255, 255, 255, 255)
    assert colors(59, 46, 61, 50) == {button}
    assert colors(72, 46, 74, 50) == {white}
    assert colors(111, 47, 113, 49) == {progress_blue}
    # Edges need intermediate coverage, not a binary staircase.
    assert len(colors(63, 39, 83, 57) - {button, white}) >= 10
    assert len(colors(54, 30, 70, 48)) >= 15
    assert len(colors(107, 43, 117, 53)) >= 6
    assert len({a for _, _, _, a in colors(46, 21, 73, 48) if 50 < a < 250}) >= 10
    assert len(colors(348, 39, 379, 56)) >= 20
    print("1.72s, 220.5 pt rail, blue transport, edge coverage and identical 2x pixels through 2560 pt passed")
    client.send("pageClosed")


def check_output(client, tmp):
    # A host file descriptor must remain valid. Never create a target,
    # replace a link, touch another document or write a remote frame.
    sample = tmp / "output-test.wav"
    fixture(sample)
    original = sample.read_bytes()
    client.open(sample)
    with tempfile.TemporaryDirectory(prefix="winc-view-") as folder:
        directory = Path(folder)
        used = directory / "existing"
        used.write_bytes(b"do not overwrite")
        missing = directory / "missing"
        empty = directory / "target"
        empty.touch()
        link = directory / "link"
        if os.name == "nt":
            os.link(empty, link)
        else:
            link.symlink_to(empty)
        for path, remote in [(sample, None), (used, None), (missing, None), (link, None), (empty, {"host": "test"})]:
            client.request += 1
            client.send("canvasFrame", 1, client.request, id="bar", width=1000, height=192, scale=2,
                        initial=True, format="rgbaFile", target={"path": str(path), "token": 73, "remote": remote})
            assert client.expect(client.request, error=True)["code"] == -32800
        assert used.read_bytes() == b"do not overwrite"
        assert not missing.exists() and link.exists() and empty.stat().st_size == 0
        assert sample.read_bytes() == original
    client.send("pageClosed")
    print("File output safety passed")


def check_time(client, tmp):
    sample = tmp / "two-minutes.wav"
    fixture(sample, 120)
    assert check_bar(client.open(sample)).endswith("02:00")
    start = client.frame()
    assert client.frame(initial=False) is None
    assert area(start, 46, 22, 47, 23)[3] < 50  # clear outside rounded corners
    assert area(start, 250, 35, 251, 36)[3] == 255
    assert 114 <= progress(start) <= 116
    last = start
    for sec in (1, 8, 9, 10, 11, 59, 60, 61, 88, 111, 119):
        image = client.frame(key("Home"), *([key("ArrowRight")] * sec))
        stable_except_time_and_fill(last, image)
        assert progress(image) > progress(last)
        assert area(last, 341, 36, 380, 60) != area(image, 341, 36, 380, 60)
        last = image
    assert client.frame(key("Home")) == start
    assert client.frame(*click(20, 8)) == start
    middle = client.frame(point("down", 217.5))
    assert 220 < progress(middle) < 225
    assert progress(client.frame(point("move", 600))) == 329
    assert client.frame(point("up", -50)) == start
    assert client.frame(point("down", 217.5), {"type": "cancel"}, point("move", 350)) == middle
    assert client.frame(key("ArrowLeft"), key("ArrowRight")) == middle
    for width, scale in [(720, 1.67), (370, 2), (244, 2), (160, 1), (84, 2)]:
        resized = client.frame(width=width, scale=scale, initial=False)
        assert resized and max(resized[3::4]) == 255
    assert client.frame() == middle
    client.send("pageClosed")
    print("Stable time, capsule, drag, keyboard, 1x/2x and narrow layouts passed")


def long_fixture(path, seconds):
    # A sparse WAV contains signed 16-bit silence. Even a ten-hour fixture
    # occupies only a header and a few filesystem blocks on APFS.
    rate = 8000
    size = seconds * rate * 2
    header = struct.pack("<4sI4s4sIHHIIHH4sI", b"RIFF", size + 36, b"WAVE", b"fmt ", 16,
                         1, 1, rate, 2 * rate, 2, 16, b"data", size)
    with path.open("wb") as handle:
        handle.write(header)
        handle.truncate(len(header) + size)


def check_hours(client, tmp, playback):
    for hours, left, right in [(1, 319, 373), (10, 303, 367)]:
        sample = tmp / f"hours-{hours}.wav"
        long_fixture(sample, 3600 * hours + 1)
        assert check_bar(client.open(sample)).endswith(f"{hours}:00:01")
        start = client.frame()
        sought = client.frame(*click(160))
        assert 163 < progress(sought) < 166
        before = client.frame(key("End"), key("ArrowLeft"), key("ArrowLeft"))
        after = client.frame(key("ArrowRight"))
        assert progress(after) > progress(sought) > progress(start)
        # Only the elapsed digits can differ. At this duration one second
        # of progress is less than half a pixel at the very end.
        assert area(before, 0, 0, left, 96) == area(after, 0, 0, left, 96)
        assert area(before, right, 0, 500, 96) == area(after, right, 0, 500, 96)
        assert area(before, left, 36, right, 60) != area(after, left, 36, right, 60)
        assert before[3::4] == after[3::4]
        compact_after = client.frame(width=260)
        compact_before = client.frame(key("ArrowLeft"), width=260)
        assert compact_before != compact_after and compact_after[3::4] == compact_before[3::4]
        assert client.frame() == before
        if not playback:
            client.send("pageClosed")
            continue
        client.frame(key("Space"))
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline:
            client.expect("redrawCanvas", item="bar")
            playing = client.frame()
            if area(playing, left, 36, right, 60) == area(after, left, 36, right, 60):
                break
        else:
            raise AssertionError(f"playback did not cross {hours}h")
        assert client.frame(key("Space")) == after
        client.send("pageClosed")
    print("1h and 10h rollover, seek and compact layout passed", "(with silent playback)" if playback else "")


def run(client, tmp, playback):
    silent = tmp / "安静 2s.WAV"
    fixture(silent)
    client.send("initialize", protocol=1, locale="zh-CN")
    variants = [silent]
    if shutil.which("ffmpeg"):
        for ext in ("mp3", "m4a", "aac", "flac", "caf", "aif", "aiff"):
            out = tmp / ("silent." + ext)
            subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-i", str(silent), str(out)],
                           check=True, timeout=10)
            variants.append(out)
    for path in variants:
        check_bar(client.open(path))
        client.send("pageClosed")
    print("Single canvas:", ", ".join(p.suffix for p in variants))
    check_edges(client, tmp)
    check_output(client, tmp)
    check_time(client, tmp)
    check_hours(client, tmp, playback)
    if not playback:
        check_bar(client.open(silent))
        check_bar(client.open(silent, tab=2))
        start = client.frame()
        assert client.frame(*click(250), tab=2) != start
        assert client.frame() == start
        client.send("pageClosed", 2)
        broken = tmp / "broken.mp3"
        broken.write_bytes(b"invalid")
        assert client.open(broken, 3)[0]["tone"] == "warning"
        assert client.open(silent, 4, {"host": "test"})[0]["tone"] == "warning"
        client.send("pageClosed")
        print("Tab isolation, corrupt and remote file rejection passed")
        client.send("exit")
        assert client.proc.wait(timeout=3) == 0
        return

    short = tmp / "short.wav"
    fixture(short, 0.25)
    assert check_bar(client.open(short)).endswith("0.250s")
    short_start = client.frame()
    later = client.frame(key("ArrowRight"))
    assert area(short_start, 0, 0, 100, 96) == area(later, 0, 0, 100, 96)
    assert area(short_start, 380, 0, 500, 96) == area(later, 380, 0, 500, 96)
    assert progress(short_start) < progress(later)
    client.frame(*click(70))
    deadline = time.monotonic() + 3
    while True:
        client.expect("redrawCanvas", item="bar")
        if client.frame() == short_start:
            break
        assert time.monotonic() < deadline, "no end-of-playback reset"
    client.send("pageClosed")

    assert check_bar(client.open(silent)).endswith("2.00s")
    start = client.frame()
    playing = client.frame(*click(72))
    assert area(start, 63, 39, 83, 57) != area(playing, 63, 39, 83, 57)
    assert area(start, 0, 0, 63, 96) == area(playing, 0, 0, 63, 96)
    client.expect("redrawCanvas", item="bar")
    time.sleep(0.08)
    moved = client.frame()
    assert progress(moved) > progress(playing)
    stopped = client.frame(key("Space"))
    assert area(stopped, 0, 0, 100, 96) == area(start, 0, 0, 100, 96)
    time.sleep(0.1)
    assert client.frame() == stopped
    print("Button, precise subsecond timing, silent playback, pause and end reset passed")

    client.frame(key("Space"))
    check_bar(client.open(silent, tab=2))
    paused = client.frame()
    assert area(paused, 0, 0, 100, 96) == area(start, 0, 0, 100, 96)
    assert client.frame(tab=2) == start
    assert progress(client.frame(*click(250), tab=2)) > 250
    client.send("pageClosed", 2)
    broken = tmp / "broken.mp3"
    broken.write_bytes(b"invalid")
    assert client.open(broken, 3)[0]["tone"] == "warning"
    assert client.open(silent, 4, {"host": "test"})[0]["tone"] == "warning"
    assert client.frame() == paused
    client.send("pageClosed")
    client.send("exit")
    assert client.proc.wait(timeout=3) == 0
    print("Tab isolation, corrupt file, remote file and shutdown passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plugin", nargs="?", type=Path, default=DEFAULT_PLUGIN)
    parser.add_argument("--program", type=Path, help="Override the staged executable")
    parser.add_argument("--no-playback", action="store_true", help="For CI hosts without an audio output")
    args = parser.parse_args()
    PLUGIN = args.plugin.resolve()
    manifest = json.loads((PLUGIN / "plugin.json").read_text())
    assert manifest["id"] == "sorosunrain.audio-preview"
    program = manifest["main"]["command"]
    if isinstance(program, dict):
        program = program["windows" if os.name == "nt" else "macos"]
    command = [str(args.program.resolve()) if args.program else program.replace("${plugin:dir}", str(PLUGIN))]
    with tempfile.TemporaryDirectory() as folder:
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as process:
            try:
                run(Client(process), Path(folder), not args.no_playback)
            finally:
                if process.poll() is None:
                    process.terminate()
