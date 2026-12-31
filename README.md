<p align="center"><img src="docs/banner.webp" alt="Blackdisk: see what fills your drive" width="100%"></p>

<p align="center">
  <a href="https://github.com/knightyo/blackdisk/releases/latest"><b>Download for Windows, Linux and Mac</b></a>
  &nbsp;·&nbsp; <a href="https://knightyo.github.io/blackdisk/">Website</a>
  &nbsp;·&nbsp; <a href="#what-it-does">What it does</a>
  &nbsp;·&nbsp; <a href="#how-to-use-it">How to use it</a>
  &nbsp;·&nbsp; <a href="#is-it-safe">Is it safe?</a>
  &nbsp;·&nbsp; <a href="#for-developers">For developers</a>
</p>

Your drive is full and nothing tells you why. Blackdisk scans it, shows every folder by size and lets you
clean up without breaking anything. It is free and open source, for Windows, Linux and Mac. The Mac app is a first version.

<p align="center"><img src="docs/demo.webp" alt="Clicking through the rings, from the whole drive into a game folder and back" width="100%"></p>

## What it does

### Shows your whole drive in one picture

The bigger the slice, the more space it takes. The inner ring is your drive, and every ring further out is one folder
deeper. Click a slice to go in, click the middle to come back out.

<img src="docs/rings.webp" alt="The rings: a drive with games, users, programs and Windows" width="100%">

### Tells you what grew

Blackdisk remembers how big everything was at the last scans. When 40 GB is suddenly gone, you see where it went.

<img src="docs/grew.webp" alt="What grew: a list of folders with how much bigger they got in a week" width="100%">

### Finds the big things, in the way you like

<table>
  <tr>
    <td width="50%"><img src="docs/files.webp" alt="The biggest files on the drive"><br><b>Biggest files</b><br>The largest files on the drive in one list. Search by name or type, like <code>mp4</code>.</td>
    <td width="50%"><img src="docs/tree.webp" alt="The folder tree"><br><b>Folder tree</b><br>Every folder with its size and its share, for when you want to look step by step.</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/types.webp" alt="Space per type of file"><br><b>File types</b><br>Is it games, videos or photos? Click a type to see its files.</td>
    <td width="50%"><img src="docs/home.webp" alt="The start screen with a drive"><br><b>Any drive or folder</b><br>Scan a whole drive, a USB stick, or just the one folder you suspect.</td>
  </tr>
</table>

### Finds what you can miss

- **As much space as you need.** Say how much, like 50 GB. Blackdisk marks caches and build files first, then duplicates, and stops when it's enough. Old files and large programs are in the same list, and those you pick yourself. Nothing goes before you have seen the list.
- **Duplicates.** Files you have twice, compared byte for byte. You choose which one stays. Programs and games are left alone, because they need their copies.
- **Old and big files.** Your own files of 10 MB and up that nobody touched for half a year, a year or longer. It's a choice in the list of biggest files.
- **Games and apps** (Windows). Everything that's installed, with the biggest on top, and a button that starts the program's own uninstaller. Folders with the program's name that it leaves behind go to the Recycle Bin by themselves, also when there are settings or saved games in them. **Undo** brings those back.
- **Two scans on the rings.** Pick two dates: what grew turns orange, what shrank or disappeared turns blue.
- **Open from Explorer** (Windows). Right-click a folder or drive. On Windows 11 it's under *Show more options*, and you can turn it off on the start screen.
- **A warning when a drive is almost full** (Windows). Off until you turn it on. A second, tiny copy without a window then looks every ten minutes and uses about 1 MB of memory.

<img src="docs/room.webp" alt="Free up space: caches and duplicates are marked to get 50 GB" width="100%">

<img src="docs/compare.webp" alt="Two scans on the rings: what grew is orange, what got smaller is blue" width="100%">

### Cleans up without regrets

Drag things into the bar at the bottom, look at the list once more and delete them. They go to the Recycle Bin (the Trash on Linux and Mac), and one
click on **Undo** brings them back. Blackdisk also points out caches and build files, which programs make again when they need them.

<img src="docs/delete.webp" alt="The question before deleting, with a list of what goes to the Recycle Bin" width="100%">

## How to use it

| | File | |
| --- | --- | --- |
| **Windows** | `Blackdisk_…_x64-setup.exe` | Tested on Windows 11 |
| **Linux** | `Blackdisk_…_amd64.deb` | Ubuntu, Debian and Mint, tested on Ubuntu 22.04 |
| **Linux** | `Blackdisk_…_amd64.AppImage` | Other distributions |
| **Mac** | `Blackdisk_…_universal.dmg` | First version, for macOS 13 or newer. Tested on macOS 26 with an Apple chip, not yet with an Intel one |

**[Get the file for your computer](https://github.com/knightyo/blackdisk/releases/latest)**, then:

### On Windows

1. Open the installer. Windows may say **"Windows protected your PC"**, because the app has no paid signature yet. Click **More info**, then **Run anyway**.
2. Start Blackdisk and say **Yes** when Windows asks for administrator rights. That is what makes the scan so fast. With **No** it works too, only slower.
3. Click **Scan**.

When there is a new version, a button appears at the top. One click installs it.

### On Linux

1. Open the `.deb` to install it, or run `sudo apt install ./Blackdisk_*_amd64.deb` in its folder. For the AppImage, allow it to run with `chmod +x` and open it.
2. Click **Scan** and type your password when Linux asks for it. That is what makes the scan so fast. If you close the question it works too, only slower.

The fast scan is for ext4 drives, which is what Ubuntu, Debian and Mint use, and for the older ext2 and ext3. Btrfs and others are scanned folder by folder.

The Linux app doesn't tell you about new versions yet, so look here now and then.

### On a Mac

1. Open the `.dmg` and drag Blackdisk into Applications.
2. Open it. Your Mac says it can't check the app, because it has no paid signature yet. Click **Done**.
3. Go to **System Settings > Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.
4. Click **Scan** and allow the folders your Mac asks about. A folder you don't allow isn't counted.

The Mac app doesn't tell you about new versions yet either. If something doesn't work, please [open an issue](https://github.com/knightyo/blackdisk/issues).

## Fast and small

On Windows:

| | |
| --- | --- |
| Scanning a whole drive as administrator | about **0.6 seconds** |
| The same drive without administrator rights | 25 to 50 seconds |
| Memory of Blackdisk itself, with a whole drive open | about **60 MB** |
| Download | 1.8 MB |

Measured on one PC with Windows 11, a Ryzen 9 3900X and a 1 TB NVMe drive with about a million files and folders. On a hard disk or an older PC it takes longer.

On Linux:

| | |
| --- | --- |
| Scanning a whole ext4 drive with your password | about **3 seconds**, and well under a second when you scan it again |
| The same drive without your password | 20 to 80 seconds |

Measured on a rented server from GitHub with Ubuntu 22.04 and about a million files. Typing the password is not included.

## Is it safe?

- **Nothing is deleted for good behind your back.** Things go to the Recycle Bin first. Only the button *Empty Recycle Bin* (*Empty Trash* on Linux and Mac) removes them for good, and it asks before it does.
- **Your system is off limits.** System folders and files have a lock and can't be deleted from the app.
- **Your files stay your business.** A scan reads names and sizes. Only when you look for duplicates does Blackdisk read what is inside files, to compare them. It sends nothing about them anywhere. The only thing it goes online for is asking GitHub whether there is a new version.
- **Updates are signed.** An update that was tampered with is refused.

## For developers

The scanner and everything that touches files is Rust, the window is [Tauri](https://tauri.app) and the screens are [Svelte](https://svelte.dev) with [Motion](https://motion.dev).

<details>
<summary><b>How the fast scan works</b></summary>
<br>

NTFS keeps one table with every file on the drive, the MFT. With administrator rights Blackdisk reads that table directly
instead of walking through the folders: one handle, unbuffered, up to 16 reads at the same time. Everything ends up in a compact tree of 16 bytes per file plus its name.

On Linux an ext4 drive has tables with the size of every file, and the names are in the blocks of each folder. Blackdisk reads the
tables first and then those blocks in the order they have on the disk. The app itself never gets more rights. A second copy without a
window does, after you typed your password. All it can do is read this list and hand it over, and then it is gone.

Without those rights, and for single folders, it goes folder by folder on several threads. To compare both, from an administrator terminal:

```powershell
cargo run --release --manifest-path scanner/Cargo.toml --example compare -- C:\ report.txt
```

</details>

<details>
<summary><b>How "What grew" remembers</b></summary>
<br>

Every scan saves the size of each file and folder of 1 MB or more in `%LOCALAPPDATA%\app.blackdisk.desktop\history` (`~/.local/share/app.blackdisk.desktop/history` on Linux, `~/Library/Application Support/app.blackdisk.desktop/history` on a Mac), about
two megabytes for a million files and folders. The names are in it too, because the rings need them, so what you deleted can still be listed there until that scan is thrown away. Nothing in it leaves your computer. The last two scans are kept, the first of
each day for a week and the first of each week for five weeks. Scans with and without administrator rights are compared separately, because they don't see the same files.

</details>

<details>
<summary><b>How it stays small in memory</b></summary>
<br>

`--disable-gpu` in `tauri.conf.json` draws the window without the graphics card, which saves around 300 MB of driver and browser
memory. `--in-process-gpu` and `NetworkServiceInProcess2` keep two helper processes inside the main one, about 15 MB less.
Because of that, nothing large on screen uses a CSS `backdrop-filter`: the glass is painted, and only the small windows on top really blur.

On Windows, WebView2 is asked to use less memory when another window has been in front for a few seconds, and to use what it needs when you
come back. If you only minimize Blackdisk, that saves little for now.

</details>

<details>
<summary><b>Build, test and release it</b></summary>
<br>

You need [Node](https://nodejs.org) and [Rust](https://rustup.rs). On Windows also the C++ build tools of Visual Studio, and on Linux [what Tauri needs](https://tauri.app/start/prerequisites/#linux).

```powershell
npm install
npm run app
```

`npx tauri dev` opens it with live reload. If the path to the folder is very long, set `CARGO_TARGET_DIR` to a short one first.

```powershell
cargo test --manifest-path scanner/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

The test that really empties the Recycle Bin only runs when asked for, and refuses to when there is anything in it:
`cargo test --manifest-path src-tauri/Cargo.toml empties -- --ignored`

Every push is tested on Windows, macOS and Linux by `.github/workflows/build.yml`. The Linux and Mac files of a release come from there.

For a release, raise the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, run `npm run release`
and upload the two files from `release/` to a GitHub release named `v` plus the version. That needs the private signing key, which is not in this project.

</details>

<details>
<summary><b>Where to find what</b></summary>
<br>

| Folder | What it does |
| --- | --- |
| `scanner/src/mft.rs`, `ext4.rs` | The fast scan on Windows and Linux |
| `scanner/src/lib.rs` | The scan folder by folder |
| `scanner/src/list_unix.rs` | Reads folders on Linux and Mac, and stays on one drive |
| `scanner/src/snapshot.rs` | Remembers sizes, finds what grew and compares two scans |
| `scanner/src/twins.rs` | Finds files with the same content |
| `src-tauri/src/main.rs` | Commands the screens call |
| `src-tauri/src/find.rs`, `mine.rs` | Old files, duplicates, suggestions for making room, and which files are your own |
| `src-tauri/src/apps.rs` | Installed programs, their uninstallers and what those leave behind |
| `src-tauri/src/menu.rs`, `watch.rs` | The right-click option and the warning for a full drive |
| `src-tauri/src/helper.rs` | Asks for the password on Linux and gets the list of files |
| `src-tauri/src/bin.rs`, `trash.rs` | Recycle Bin and Trash, undo and emptying |
| `src-tauri/src/windows.rs`, `unix.rs` | Drives, rights and the file manager |
| `src-tauri/src/protect.rs` | What may never be deleted |
| `src/lib/rings.js` | Draws the rings |
| `site/` | The website. `npm run site:show` opens it on your own computer |

</details>

## Thanks

Icons by [Lucide](https://lucide.dev) (ISC), typeface [Geist](https://vercel.com/font) (OFL). The pictures on this page show an invented drive.

## License

[MIT](LICENSE)