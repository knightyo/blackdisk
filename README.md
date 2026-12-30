<p align="center"><img src="docs/banner.webp" alt="Blackdisk: see what fills your drive" width="100%"></p>

<p align="center">
  <a href="https://github.com/Aydinhodev/blackdisk/releases/latest"><b>Download for Windows and Linux</b></a>
  &nbsp;·&nbsp; <a href="https://aydinhodev.github.io/blackdisk/">Website</a>
  &nbsp;·&nbsp; <a href="#what-it-does">What it does</a>
  &nbsp;·&nbsp; <a href="#how-to-use-it">How to use it</a>
  &nbsp;·&nbsp; <a href="#is-it-safe">Is it safe?</a>
  &nbsp;·&nbsp; <a href="#for-developers">For developers</a>
</p>

Your drive is full and nothing tells you why. Blackdisk scans it, shows every folder by size and lets you
clean up without breaking anything. It is free and open source, for Windows and Linux. The Mac version is in development.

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

### Cleans up without regrets

Drag things into the bar at the bottom, look at the list once more and delete them. They go to the Recycle Bin (the Trash on Linux), and one
click on **Undo** brings them back. Blackdisk also points out caches and build files, which programs make again when they need them.

<img src="docs/delete.webp" alt="The question before deleting, with a list of what goes to the Recycle Bin" width="100%">

## How to use it

| | File | |
| --- | --- | --- |
| **Windows** | `Blackdisk_…_x64-setup.exe` | Tested on Windows 11 |
| **Linux** | `Blackdisk_…_amd64.deb` | Ubuntu, Debian and Mint, tested on Ubuntu 22.04 |
| **Linux** | `Blackdisk_…_amd64.AppImage` | Other distributions |
| **Mac** | | In development |

**[Get the file for your computer](https://github.com/Aydinhodev/blackdisk/releases/latest)**, then:

### On Windows

1. Open the installer. Windows may say **"Windows protected your PC"**, because the app has no paid signature yet. Click **More info**, then **Run anyway**.
2. Start Blackdisk and say **Yes** when Windows asks for administrator rights. That is what makes the scan so fast. With **No** it works too, only slower.
3. Click **Scan**.

When there is a new version, a button appears at the top. One click installs it.

### On Linux

1. Open the `.deb` to install it, or run `sudo apt install ./Blackdisk_*_amd64.deb` in its folder. For the AppImage, allow it to run with `chmod +x` and open it.
2. Click **Scan**. The table that makes it so fast on Windows doesn't exist here, so it goes folder by folder and a full drive can take a minute or more.

The Linux app doesn't tell you about new versions yet, so look here now and then.

## Fast and small

On Windows:

| | |
| --- | --- |
| Scanning a whole drive as administrator | about **0.6 seconds** |
| The same drive without administrator rights | 25 to 50 seconds |
| Memory of Blackdisk itself, with a whole drive open | about **50 MB** |
| Download | 1.7 MB |

Measured on one PC with Windows 11, a Ryzen 9 3900X and a 1 TB NVMe drive with about a million files and folders. On a hard disk or an older PC it takes longer.

## Is it safe?

- **Nothing is deleted for good behind your back.** Things go to the Recycle Bin first. Only the button *Empty Recycle Bin* (*Empty Trash* on Linux) removes them for good, and it asks before it does.
- **Your system is off limits.** System folders and files have a lock and can't be deleted from the app.
- **Your files stay your business.** Blackdisk reads names and sizes, not what is inside your files, and sends nothing about them anywhere. The only thing it goes online for is asking GitHub whether there is a new version.
- **Updates are signed.** An update that was tampered with is refused.

## For developers

The scanner and everything that touches files is Rust, the window is [Tauri](https://tauri.app) and the screens are [Svelte](https://svelte.dev) with [Motion](https://motion.dev).

<details>
<summary><b>How the fast scan works</b></summary>
<br>

NTFS keeps one table with every file on the drive, the MFT. With administrator rights Blackdisk reads that table directly
instead of walking through the folders: one handle, unbuffered, up to 16 reads at the same time. Everything ends up in a compact tree of 16 bytes per file plus its name.

Without those rights, and for single folders, it goes folder by folder on several threads. To compare both, from an administrator terminal:

```powershell
cargo run --release --manifest-path scanner/Cargo.toml --example compare -- C:\ report.txt
```

</details>

<details>
<summary><b>How "What grew" remembers</b></summary>
<br>

Every scan saves the size of each file and folder of 1 MB or more in `%LOCALAPPDATA%\app.blackdisk.desktop\history` (`~/.local/share/app.blackdisk.desktop/history` on Linux), about
half a megabyte for a million entries. There are no names in it, only a code for each path. The last two scans are kept, the first of
each day for a week and the first of each week for five weeks. Scans with and without administrator rights are compared separately, because they don't see the same files.

</details>

<details>
<summary><b>How it stays small in memory</b></summary>
<br>

`--disable-gpu` in `tauri.conf.json` draws the window without the graphics card, which saves around 300 MB of driver and browser
memory. `--in-process-gpu` and `NetworkServiceInProcess2` keep two helper processes inside the main one, about 15 MB less.
Because of that, nothing large on screen uses a CSS `backdrop-filter`: the glass is painted, and only the small windows on top really blur.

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

Every push is tested on Windows, macOS and Linux by `.github/workflows/build.yml`. The Linux files of a release come from there.

For a release, raise the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, run `npm run release`
and upload the two files from `release/` to a GitHub release named `v` plus the version. That needs the private signing key, which is not in this project.

</details>

<details>
<summary><b>Where to find what</b></summary>
<br>

| Folder | What it does |
| --- | --- |
| `scanner/src/mft.rs` | The fast scan |
| `scanner/src/lib.rs` | The scan folder by folder |
| `scanner/src/list_unix.rs` | Reads folders on Linux and Mac, and stays on one drive |
| `scanner/src/snapshot.rs` | Remembers sizes and finds what grew |
| `src-tauri/src/main.rs` | Commands the screens call |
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