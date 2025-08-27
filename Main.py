import os
import shutil
import subprocess
from pathlib import Path
import tkinter as tk
from tkinter import simpledialog
from PIL import Image, ImageTk, ImageGrab
import keyboard
import win32gui

# ---------------- CONFIG ---------------- #
SCREENSHOTS_FOLDER = Path.home() / "Pictures" / "Screenshots"
processed_files = set()
last_clipboard_id = None
last_folder = None
last_capture = None
snapvault_active = True  # Toggle updates on/off

APP_MAP = {
    "Discord": "Discord",
    "Visual Studio Code": "VSCode",
    "Fortnite": "Fortnite"
}

SOFTWARE_NAME = "SnapVault"
SUBTITLE = "Made by ReallyCrin"
LOGO_PATH = Path("assets/logo.jpg")   # Replace with your logo
ICON_PATH = Path("assets/icon.ico")   # Replace with your .ico icon

# ---------------- GUI SETUP ---------------- #
root = tk.Tk()
root.title(SOFTWARE_NAME)
root.geometry("400x650+100+100")
root.resizable(False, False)
root.attributes("-topmost", True)

# Window icon
if ICON_PATH.exists():
    root.iconbitmap(ICON_PATH)

# Background
canvas = tk.Canvas(root, width=400, height=650)
canvas.pack(fill="both", expand=True)
canvas.create_rectangle(0, 0, 400, 650, fill="#1e1e2f", outline="")

frame = tk.Frame(canvas, bg="#1e1e2f")
frame.place(relx=0.5, rely=0.02, anchor="n")

# Logo
if LOGO_PATH.exists():
    img = Image.open(LOGO_PATH)
    img = img.resize((120, 120))
    photo = ImageTk.PhotoImage(img)
    logo_label = tk.Label(frame, image=photo, bg="#1e1e2f")
    logo_label.pack(pady=5)

# Header
title_label = tk.Label(frame, text=SOFTWARE_NAME, font=("Segoe UI", 20, "bold"), fg="white", bg="#1e1e2f")
title_label.pack(pady=2)

subtitle_label = tk.Label(frame, text=SUBTITLE, font=("Segoe UI", 12), fg="#cccccc", bg="#1e1e2f")
subtitle_label.pack(pady=2)

# Status label + toggle
status_frame = tk.Frame(frame, bg="#1e1e2f")
status_frame.pack(pady=10)

status_label_text = tk.StringVar()
status_label_text.set("✅ SnapVault running...")

def toggle_snapvault():
    global snapvault_active
    snapvault_active = not snapvault_active
    update_status("SnapVault Enabled" if snapvault_active else "SnapVault Disabled")

def update_status(msg):
    mark = "✅" if snapvault_active else "❌"
    status_label_text.set(f"{mark} {msg}")

status_label = tk.Label(status_frame, textvariable=status_label_text, font=("Segoe UI", 12), fg="white", bg="#1e1e2f")
status_label.pack(side=tk.LEFT)

toggle_button = tk.Button(status_frame, text="Toggle", command=toggle_snapvault, bg="#4CAF50", fg="white", relief="flat")
toggle_button.pack(side=tk.LEFT, padx=5)

# Buttons for last folder / last capture
btn_frame = tk.Frame(frame, bg="#1e1e2f")
btn_frame.pack(pady=10)

def open_last_folder():
    if last_folder and last_folder.exists():
        subprocess.Popen(f'explorer "{last_folder}"')
    else:
        update_status("No folder available")

def open_last_capture():
    if last_capture and last_capture.exists():
        subprocess.Popen(f'explorer "{last_capture}"')
    else:
        update_status("No capture available")

btn_open_folder = tk.Button(btn_frame, text="Open Last Folder", command=open_last_folder, bg="#4CAF50", fg="white", relief="flat", width=16)
btn_open_folder.pack(side=tk.LEFT, padx=5)

btn_open_capture = tk.Button(btn_frame, text="Open Last Capture", command=open_last_capture, bg="#4CAF50", fg="white", relief="flat", width=16)
btn_open_capture.pack(side=tk.LEFT, padx=5)

# ---------------- Bottom preview + buttons ---------------- #
bottom_frame = tk.Frame(frame, bg="#1e1e2f")
bottom_frame.pack(pady=20)

thumbnail_img = None
thumbnail_label = tk.Label(bottom_frame, bg="#1e1e2f")
thumbnail_label.pack(pady=5)

def rename_last_capture():
    global last_capture, thumbnail_img
    if not snapvault_active:
        update_status("SnapVault Disabled")
        return
    if last_capture and last_capture.exists():
        new_name = simpledialog.askstring("Rename", "Enter new name (without extension):")
        if new_name:
            new_path = last_capture.parent / f"{new_name}.png"
            last_capture.rename(new_path)
            last_capture = new_path
            update_status(f"Renamed last capture → {new_name}.png")
            # Update thumbnail
            img = Image.open(last_capture)
            img.thumbnail((120, 120))
            thumbnail_img = ImageTk.PhotoImage(img)
            thumbnail_label.config(image=thumbnail_img)
    else:
        update_status("No capture to rename")

btn_rename = tk.Button(bottom_frame, text="Rename Last Capture", bg="#f44336", fg="white", relief="flat", width=32, command=rename_last_capture)
btn_rename.pack(pady=5)

# ---------------- Screenshot handling ---------------- #
def get_normalized_window_name():
    hwnd = win32gui.GetForegroundWindow()
    title = win32gui.GetWindowText(hwnd) or ""
    for key, folder_name in APP_MAP.items():
        if key.lower() in title.lower():
            return folder_name
    if title.strip() == "":
        return None
    safe_name = "".join(c for c in title if c.isalnum() or c in (" ", "_", "-")).strip()
    return safe_name if safe_name else None

def get_next_filename(folder: Path, base_name: str) -> str:
    existing = [f.stem for f in folder.glob("*.png") if f.stem.startswith(base_name)]
    numbers = [int(f[len(base_name):]) for f in existing if f[len(base_name):].isdigit()]
    next_number = max(numbers)+1 if numbers else 1
    return f"{base_name}{next_number}.png"

def save_clipboard_screenshot():
    global last_clipboard_id, last_folder, last_capture, thumbnail_img
    if not snapvault_active:
        return
    window_name = get_normalized_window_name()
    if not window_name:
        update_status("Couldn't find window name")
        return

    img = ImageGrab.grabclipboard()
    if img is None:
        return
    img_id = id(img)
    if img_id == last_clipboard_id:
        return
    last_clipboard_id = img_id

    folder_path = SCREENSHOTS_FOLDER / window_name
    folder_path.mkdir(exist_ok=True)
    filename = get_next_filename(folder_path, window_name)
    filepath = folder_path / filename
    img.save(filepath)

    last_folder = folder_path
    last_capture = filepath
    update_status(f"'{window_name}' Saved")

    thumb = img.copy()
    thumb.thumbnail((120, 120))
    thumbnail_img = ImageTk.PhotoImage(thumb)
    thumbnail_label.config(image=thumbnail_img)

def move_auto_screenshot(file_path):
    if not snapvault_active:
        return
    global last_folder, last_capture, thumbnail_img
    window_name = get_normalized_window_name()
    if not window_name:
        update_status("Couldn't find window name")
        return

    folder_path = SCREENSHOTS_FOLDER / window_name
    folder_path.mkdir(exist_ok=True)
    filename = get_next_filename(folder_path, window_name)
    target_path = folder_path / filename
    shutil.move(str(file_path), str(target_path))
    processed_files.add(file_path)

    last_folder = folder_path
    last_capture = target_path
    update_status(f"'{window_name}' Saved")

    img = Image.open(target_path)
    img.thumbnail((120, 120))
    thumbnail_img = ImageTk.PhotoImage(img)
    thumbnail_label.config(image=thumbnail_img)

# ---------------- MAIN LOOP ---------------- #
pending_snips = []

def check_screenshots():
    if snapvault_active:
        if keyboard.is_pressed("windows+shift+s"):
            window_name = get_normalized_window_name()
            if window_name and (not pending_snips or pending_snips[-1] != window_name):
                pending_snips.append(window_name)
                save_clipboard_screenshot()

        # Auto-saved screenshots
        for file_path in SCREENSHOTS_FOLDER.glob("*.png"):
            if file_path not in processed_files:
                move_auto_screenshot(file_path)
    else:
        pending_snips.clear()
        status_label_text.set("❌ SnapVault Disabled")

    root.after(500, check_screenshots)

root.after(500, check_screenshots)
root.mainloop()
