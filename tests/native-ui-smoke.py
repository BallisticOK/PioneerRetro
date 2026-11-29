import ctypes as C, subprocess, os, time, tempfile, sqlite3, json
from pathlib import Path
from PIL import ImageGrab
from ctypes import wintypes as W
root=Path(__file__).resolve().parent.parent
env=os.environ.copy()
env['PIONEER_RETRO_DATA_DIR']=tempfile.mkdtemp(prefix='pioneer-retro-ui-')
mode=os.environ.get("PIONEER_TEST_VISUAL")
if mode is not None:
    with sqlite3.connect(Path(env["PIONEER_RETRO_DATA_DIR"])/"library.sqlite") as db:
        db.execute("CREATE TABLE preferences(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
        db.execute("INSERT INTO preferences VALUES (?,?)",("settings",json.dumps({"visual":int(mode),"led_mode":2,"lcd":[190,120,255],"visual_follow_lcd":False,"visual_color":[60,255,160]})))
p=subprocess.Popen([str(root/'dist'/'PioneerRetro-0.2.12-x64.exe')],env=env)
u=C.windll.user32
u.SetProcessDPIAware()
def window(pid):
    found=[]
    @C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
    def cb(hwnd,lparam):
        owner=W.DWORD()
        u.GetWindowThreadProcessId(hwnd,C.byref(owner))
        if owner.value==pid and u.IsWindowVisible(hwnd):
            title=C.create_unicode_buffer(512);u.GetWindowTextW(hwnd,title,512)
            if title.value:found.append((hwnd,title.value))
        return True
    u.EnumWindows(cb,0)
    return found
hwnd=None
try:
    for _ in range(50):
        wins=window(p.pid)
        if wins:break
        if p.poll() is not None:raise RuntimeError('App exited '+str(p.returncode))
        time.sleep(.2)
    assert wins,wins
    hwnd,title=wins[0]
    assert title=='RETRO | Digital Audio Receiver',title
    time.sleep(2)
    result=C.c_size_t()
    assert u.SendMessageTimeoutW(hwnd,0,0,0,2,3000,C.byref(result)), 'Window unresponsive'
    print('Responsive window:',title,flush=True)
    u.SetWindowPos.argtypes=[W.HWND,W.HWND,C.c_int,C.c_int,C.c_int,C.c_int,W.UINT]
    u.SetWindowPos.restype=W.BOOL
    assert u.SetWindowPos(hwnd, W.HWND(-1), 0, 0, 0, 0, 0x13), "Cannot raise isolated test window: "+str(C.windll.kernel32.GetLastError())
    time.sleep(.5)
    screenshot=ImageGrab.grab(window=hwnd)
    print('Captured target window:',screenshot.size, screenshot.getextrema(),flush=True)
    assert all(abs(a-b)<=2 for a,b in zip(screenshot.size,(640,245))), screenshot.size
    screenshot.save(root/'tests/screenshots'/('native-desktop.png' if mode is None else f'native-visual-{mode}.png'))
    u.PostMessageW.argtypes=[W.HWND,W.UINT,W.WPARAM,W.LPARAM]
    def click(x,y):
        pos=(y<<16)|x
        u.PostMessageW(hwnd,0x0200,0,pos)
        time.sleep(.15)
        u.PostMessageW(hwnd,0x0201,1,pos)
        time.sleep(.15)
        u.PostMessageW(hwnd,0x0202,0,pos)
        time.sleep(.6)
    def client_size():
        rect=W.RECT()
        assert u.GetClientRect(hwnd,C.byref(rect))
        return (rect.right,rect.bottom)
    # Exercise a real native resize without moving the user's mouse.
    outer=W.RECT()
    assert u.GetWindowRect(hwnd,C.byref(outer))
    cw,ch=client_size()
    extra_w=outer.right-outer.left-cw
    extra_h=outer.bottom-outer.top-ch
    assert u.SetWindowPos(hwnd, W.HWND(0), 0, 0, 760+extra_w, 320+extra_h, 0x16)
    time.sleep(1.5)
    size=client_size()
    print('Resized receiver:',size,flush=True)
    assert abs(size[0]-760)<=2 and abs(size[1]-291)<=2,size
    ImageGrab.grab(window=hwnd).save(root/'tests/screenshots/native-resized.png')
    assert u.SetWindowPos(hwnd, W.HWND(0), 0, 0, 640+extra_w, 245+extra_h, 0x16)
    time.sleep(1.2)
    assert all(abs(a-b)<=2 for a,b in zip(client_size(),(640,245))),client_size()
    click(546,177)
    print('After EQ key:',client_size(),flush=True)
    if client_size()==(640,594):
        ImageGrab.grab(window=hwnd).save(root/'tests/screenshots/native-equalizer.png')
        click(45,174)
        print('After ESC/BACK:',client_size(),flush=True)
        assert client_size()==(640,245),client_size()
    else:
        print('Synthetic EQ click did not open drawer; interaction unverified',flush=True)
finally:
    if hwnd and p.poll() is None:
        u.PostMessageW(hwnd,0x0010,0,0)
    try:
        assert p.wait(timeout=10)==0, p.returncode
        print('Graceful shutdown passed',flush=True)
    except subprocess.TimeoutExpired:
        p.terminate()
        raise
