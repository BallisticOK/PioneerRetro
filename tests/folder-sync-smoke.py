"""Exercise automatic folder refresh using an isolated Windows app profile."""
import ctypes
from ctypes import wintypes
from contextlib import closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import tempfile
import time


ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / "desktop" / "target" / "release" / "pioneer-retro.exe"
FIXTURE = next((ROOT / "tests" / "fixtures").glob("*.wav"))


def canonical(path):
    return "\\\\?\\" + str(path.resolve())


def wait_for(db_path, expected, process):
    deadline = time.monotonic() + 40
    actual = {}
    while time.monotonic() < deadline:
        assert process.poll() is None, f"Receiver exited unexpectedly: {process.returncode}"
        with closing(sqlite3.connect(db_path)) as db:
            value = db.execute("SELECT value FROM preferences WHERE key='playlists'").fetchone()
        if value:
            actual = {p["name"]: [Path(t).name for t in p["tracks"]] for p in json.loads(value[0])}
            if actual == expected:
                print("Verified:", actual, flush=True)
                return
        time.sleep(0.25)
    raise AssertionError(f"Expected {expected}, got {actual}")


def close(process):
    user32 = ctypes.windll.user32
    callback_type = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)

    @callback_type
    def callback(hwnd, _):
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if pid.value == process.pid:
            user32.PostMessageW(hwnd, 0x0010, 0, 0)
        return True

    user32.EnumWindows(callback, 0)
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()


with tempfile.TemporaryDirectory(prefix="retro-folder-sync-") as tmp:
    base = Path(tmp)
    profile, a, b = (base / name for name in ("profile", "Album A", "Album B"))
    for folder in (profile, a, b):
        folder.mkdir()
    for file in (a / "1.wav", a / "2.wav", b / "4.wav"):
        shutil.copyfile(FIXTURE, file)
    db_path = profile / "library.sqlite"
    with closing(sqlite3.connect(db_path)) as db, db:
        db.execute("CREATE TABLE preferences(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
        playlists = [
            {"name": "Custom Disc", "tracks": [], "folder": canonical(a)},
            {"name": "Manual", "tracks": [canonical(a / "1.wav")], "folder": None},
            {"name": "Album B", "tracks": [canonical(b / "4.wav")], "folder": canonical(b)},
        ]
        for key, value in (("folders", [canonical(a), canonical(b)]), ("playlists", playlists),
                           ("settings", {"radio_auto_location": False})):
            db.execute("INSERT INTO preferences VALUES (?, ?)", (key, json.dumps(value)))
    offline = base / "Offline"
    b.rename(offline)
    env = dict(os.environ, PIONEER_RETRO_DATA_DIR=str(profile))
    process = subprocess.Popen([str(EXE)], env=env)
    try:
        wait_for(db_path, {"Custom Disc": ["1.wav", "2.wav"], "Manual": ["1.wav"], "Album B": ["4.wav"]}, process)
        (a / "1.wav").unlink()
        shutil.copyfile(FIXTURE, a / "3.wav")
        (offline / "4.wav").unlink()
        offline.rename(b)
        wait_for(db_path, {"Custom Disc": ["2.wav", "3.wav"], "Manual": ["1.wav"], "Album B": []}, process)
    finally:
        close(process)
    assert process.returncode == 0, process.returncode
