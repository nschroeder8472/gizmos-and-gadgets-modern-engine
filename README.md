# Gizmos & Gadgets: modern engine

A new engine that plays the 1993 DOS game *Super Solvers: Gizmos & Gadgets* on today's
Windows, macOS and Linux, in a resizable window or full screen, with smooth scaling of the
original pictures.

The engine contains none of the game: no pictures, sounds, music or text. To play, you need
your own copy of the original DOS game.

## The game is not included

*Super Solvers: Gizmos & Gadgets* belongs to its rights holders (The Learning Company and
its successors), not to this project. Please do not ask for the game's files, in issues or
anywhere else: they will not be shared, and such requests will be closed.

## What you need

A folder holding the original DOS game's files (any letter case):

    gizmo000.dat  gizmo001.dat  gizmo002.dat  gizmo003.dat  gizmo004.dat  ssg.exe

The engine only reads these files and never changes them. The `ssg.exe` must be the game's
own DOS program: the engine reads it.

## Download and install

Download the file for your system from the
[Releases page](https://github.com/nschroeder8472/gizmos-and-gadgets-modern-engine/releases).

### Windows (64-bit)

1. Download `ssg-<version>-windows-x64.zip`.
2. Right-click it and choose **Extract All**.
3. Copy `gizmos.exe` from the extracted folder into the folder that holds the game's files
   (next to `gizmo000.dat` and `ssg.exe`).
4. Double-click `gizmos.exe` there.
5. Windows may warn that it protected your PC, because the program is not signed. Click
   **More info**, then **Run anyway**.

To start it from the Start menu or the desktop, right-click `gizmos.exe` and choose
**Pin to Start** or **Show more options > Send to > Desktop (create shortcut)**.

### macOS (Apple silicon and Intel)

1. Download `ssg-<version>-macos-universal.tar.gz` and double-click it to unpack it.
2. Drag `Gizmos & Gadgets.app` into your **Applications** folder.
3. The app is not signed. The first time, right-click (or Control-click) it and choose
   **Open**, then **Open** again. If macOS still refuses, run this in Terminal:

       xattr -dr com.apple.quarantine "/Applications/Gizmos & Gadgets.app"

### Linux (x86-64)

1. Download `ssg-<version>-linux-x64.tar.gz` and unpack it:

       tar xzf ssg-<version>-linux-x64.tar.gz

2. Copy `gizmos` into the folder that holds the game's files and run `./gizmos` there.

It needs X11 or Wayland with OpenGL, and ALSA for sound (present on most desktops).

## First start

The engine finds the game on its own when it sits in the same folder as the game's files
(Windows and Linux), or when the app sits in that folder (macOS). Otherwise it asks you
to choose the folder the first time and remembers it. To choose again later, delete
`game_dir.txt` from the saves folder (below).

You can also give the folder when starting the engine, which skips the question:

    gizmos /path/to/the/game

or set the environment variable `SSG_GAME_DIR` to it.

## Keys

| Key | Does |
|---|---|
| Arrows | Walk; Up goes through doors and the green tube, Down picks up |
| Shift + arrow | Run |
| Space | Jump |
| Ctrl | Throw a banana |
| Esc | Save and exit (asks first) |
| F1, F2, F3 (or Alt+H, Alt+F, Alt+O) | The Help, File and Options menus at the top of the screen; a click on a title works too |
| Ctrl+S | Sound on or off |
| F11 or Alt+Enter | Window or full screen |
| H | Picture style: sharp pixels, smoothed, HD art (when installed) or the original pixels |
| [ and ] | Softer or sharper edges in the sharp style |

The File menu also starts a new player or returns to the Technology Center; the Help menu
has the game's own help pages.

## Saves and settings

Players, their progress and the engine's settings (picture style, full screen) are kept
per user, not in the game's folder:

| System | Folder |
|---|---|
| Windows | `%APPDATA%\ssg-remaster` |
| macOS | `~/Library/Application Support/ssg-remaster` |
| Linux | `~/.local/share/ssg-remaster` (or `$XDG_DATA_HOME/ssg-remaster`) |

To uninstall, delete the program (the extracted folder, or the app) and, to remove saved
games too, the folder above.

## Building from source

See `engine/README.md`.

## License

The engine's code is open source under the MIT License (`LICENSE`). The license covers this
project's own code only, not the original game or anything made from its files.
