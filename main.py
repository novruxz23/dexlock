import base64
import ctypes
import mimetypes
import os
import sys
import threading
import time
from pathlib import Path
import webview


IGNORE_DIRS = {'.git', 'node_modules', '__pycache__', '.venv', 'venv', '.idea', '.vscode'}


def resource_path(rel_path):
    base = getattr(sys, '_MEIPASS', os.path.dirname(os.path.abspath(__file__)))
    return os.path.join(base, rel_path)


def get_window_hwnd(window):
    try:
        return window.native.Handle.ToInt32()
    except Exception:
        try:
            return int(window.native.Handle)
        except Exception:
            return None


def get_dpi_scale(hwnd):
    try:
        dpi = ctypes.windll.user32.GetDpiForWindow(ctypes.c_void_p(hwnd))
        if dpi and dpi > 0:
            return dpi / 96.0
    except Exception:
        pass
    try:
        hdc = ctypes.windll.user32.GetDC(0)
        dpi = ctypes.windll.gdi32.GetDeviceCaps(hdc, 88)
        ctypes.windll.user32.ReleaseDC(0, hdc)
        if dpi and dpi > 0:
            return dpi / 96.0
    except Exception:
        pass
    return 1.0


def apply_rounded_corners(window, radius=24, is_maximized=False):
    if sys.platform != 'win32':
        return
    hwnd = get_window_hwnd(window)
    if not hwnd:
        return

    user32 = ctypes.windll.user32
    gdi32 = ctypes.windll.gdi32

    try:
        DWMWA_WINDOW_CORNER_PREFERENCE = 33
        pref = 1 if is_maximized else 2
        val = ctypes.c_int(pref)
        ctypes.windll.dwmapi.DwmSetWindowAttribute(
            ctypes.c_void_p(hwnd),
            ctypes.c_uint(DWMWA_WINDOW_CORNER_PREFERENCE),
            ctypes.byref(val),
            ctypes.sizeof(val),
        )
    except Exception:
        pass

    try:
        if is_maximized:
            user32.SetWindowRgn(ctypes.c_void_p(hwnd), None, True)
            return
        rect = (ctypes.c_long * 4)()
        if not user32.GetWindowRect(ctypes.c_void_p(hwnd), ctypes.byref(rect)):
            return
        w = rect[2] - rect[0]
        h = rect[3] - rect[1]
        if w <= 0 or h <= 0:
            return
        scale = get_dpi_scale(hwnd)
        diameter = max(2, int(round(radius * 2 * scale)))
        rgn = gdi32.CreateRoundRectRgn(0, 0, w + 1, h + 1, diameter, diameter)
        user32.SetWindowRgn(ctypes.c_void_p(hwnd), rgn, True)
    except Exception:
        pass


def bring_window_to_front(window):
    """Reliably bring the window to foreground on Windows 10/11."""
    if sys.platform != 'win32':
        return
    hwnd = get_window_hwnd(window)
    if not hwnd:
        return
    try:
        user32 = ctypes.windll.user32
        SW_RESTORE = 9
        SW_SHOW = 5
        HWND_TOPMOST = -1
        HWND_NOTOPMOST = -2
        SWP_NOMOVE = 0x0002
        SWP_NOSIZE = 0x0001
        SWP_SHOWWINDOW = 0x0040

        if user32.IsIconic(ctypes.c_void_p(hwnd)):
            user32.ShowWindow(ctypes.c_void_p(hwnd), SW_RESTORE)
        else:
            user32.ShowWindow(ctypes.c_void_p(hwnd), SW_SHOW)

        # Brief topmost pulse bypasses Windows 10/11 focus stealing restriction
        user32.SetWindowPos(
            ctypes.c_void_p(hwnd), ctypes.c_void_p(HWND_TOPMOST),
            0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW
        )
        user32.SetForegroundWindow(ctypes.c_void_p(hwnd))
        user32.SetWindowPos(
            ctypes.c_void_p(hwnd), ctypes.c_void_p(HWND_NOTOPMOST),
            0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW
        )
        user32.BringWindowToTop(ctypes.c_void_p(hwnd))
    except Exception:
        pass


def collect_folder_files(folder_path, max_files=250, max_single_bytes=20 * 1024 * 1024):
    """Read picked folder files cleanly into JSON-serializable dicts for JS."""
    root = Path(folder_path)
    if not root.exists() or not root.is_dir():
        return []
    result = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in IGNORE_DIRS]
        for fname in filenames:
            if len(result) >= max_files:
                return result
            fpath = Path(dirpath) / fname
            try:
                st = fpath.stat()
                if st.st_size > max_single_bytes:
                    continue
                rel = fpath.relative_to(root).as_posix()
                mime, _ = mimetypes.guess_type(str(fpath))
                raw = fpath.read_bytes()
                result.append({
                    'name': fname,
                    'path': rel,
                    'mime': mime or 'application/octet-stream',
                    'b64': base64.b64encode(raw).decode('ascii'),
                })
            except Exception:
                continue
    return result


def start_hotkey_listener(window, api, stop_event):
    """Global Windows hotkey listener for Ctrl + F + G."""
    if sys.platform != 'win32':
        return
    user32 = ctypes.windll.user32
    VK_CONTROL = 0x11
    VK_LCONTROL = 0xA2
    VK_RCONTROL = 0xA3
    VK_F = 0x46
    VK_G = 0x47
    was_down = False
    last_trigger = 0.0

    def is_down(vk):
        return (user32.GetAsyncKeyState(vk) & 0x8000) != 0

    while not stop_event.is_set():
        ctrl = is_down(VK_CONTROL) or is_down(VK_LCONTROL) or is_down(VK_RCONTROL)
        f_key = is_down(VK_F)
        g_key = is_down(VK_G)
        all_down = ctrl and f_key and g_key

        if all_down and not was_down and (time.monotonic() - last_trigger > 1.0):
            last_trigger = time.monotonic()
            bring_window_to_front(window)
            apply_rounded_corners(window, is_maximized=api._maximized)
            try:
                window.evaluate_js('if (window.triggerQuickLaunch) window.triggerQuickLaunch(true);')
            except Exception:
                pass

        was_down = all_down
        time.sleep(0.02)


class WindowApi:
    def __init__(self):
        self._window = None
        self._maximized = False

    def set_window(self, window):
        self._window = window

    def minimize(self):
        if self._window:
            self._window.minimize()

    def toggle_maximize(self):
        if not self._window:
            return
        if self._maximized:
            self._window.restore()
            self._maximized = False
        else:
            self._window.maximize()
            self._maximized = True
        apply_rounded_corners(self._window, is_maximized=self._maximized)
        threading.Timer(0.08, lambda: apply_rounded_corners(self._window, is_maximized=self._maximized)).start()

    def close(self):
        if self._window:
            self._window.destroy()

    def pick_folder_native(self):
        """Open native Windows folder picker bypassing browser user-gesture limits."""
        if not self._window:
            return None
        try:
            dialog_type = getattr(webview, 'FileDialog', None)
            mode = dialog_type.FOLDER if dialog_type else webview.FOLDER_DIALOG
            picked = self._window.create_file_dialog(mode)
            if not picked:
                return {'cancelled': True, 'files': []}
            folder = picked[0]
            files = collect_folder_files(folder)
            return {'cancelled': False, 'folder': os.path.basename(folder), 'files': files}
        except Exception as e:
            return {'cancelled': True, 'error': str(e), 'files': []}


if __name__ == '__main__':
    api = WindowApi()
    stop_event = threading.Event()
    html_file = resource_path(os.path.join('www', 'index.html'))
    html_uri = Path(html_file).resolve().as_uri()

    window = webview.create_window(
        'GitKolay',
        url=html_uri,
        width=490,
        height=760,
        min_size=(380, 620),
        background_color='#f4f5f8',
        frameless=True,
        easy_drag=False,
        js_api=api,
    )
    api.set_window(window)

    def schedule_round():
        apply_rounded_corners(window, is_maximized=api._maximized)
        threading.Timer(0.25, lambda: apply_rounded_corners(window, is_maximized=api._maximized)).start()

    def on_closing():
        stop_event.set()

    window.events.shown += schedule_round
    window.events.resized += lambda w, h: apply_rounded_corners(window, is_maximized=api._maximized)
    window.events.closing += on_closing

    hotkey_thread = threading.Thread(
        target=start_hotkey_listener, args=(window, api, stop_event), daemon=True
    )
    hotkey_thread.start()
    webview.start(debug=False)
    stop_event.set()
