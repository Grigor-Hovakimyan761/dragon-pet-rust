# Dragon Pet Rust

A native Windows desktop dragon, written in Rust with Win32 graphics.
This is the first personal-use version, v0.1.0. It uses no WebView, JavaScript,
.NET runtime or AI service. The supplied artwork is embedded in the executable.

The dragon walks, perches on visible window tops, glides after a drop, breathes
fire, sleeps with gentle breathing, and travels through mist. Roam enables
automatic movement; Stay here keeps manual actions and gravity. Size and roaming
preferences persist beside the executable. Repeated launches do not create a
second copy in the same Windows session.

## Download and run

Download [Dragon Pet Rust v0.1.0 for Windows x64](https://github.com/Grigor-Hovakimyan761/dragon-pet-rust/releases/download/v0.1.0/Dragon-Pet-Rust-v0.1.0-windows-x64.zip).
Extract the entire ZIP, open its `Dragon-Pet-Rust` folder, then double-click
`dragon-rust.exe`. No build tools or installer are needed to run the package.
Use the dragon/tray menu's **Exit** to close it. Keep the extracted folder in a
writable location to save your size and roaming choices.

The [release page](https://github.com/Grigor-Hovakimyan761/dragon-pet-rust/releases/tag/v0.1.0)
includes a SHA-256 checksum file. The ZIP is the ready-to-run application;
GitHub's automatically generated source archives contain source code.

Right-click the dragon or click its notification-area icon for Size, Roam / Stay
here, Fly / mist jump, Lie down / sleep / Wake up, and Exit. Transparent pixels
pass mouse input through. The overlay stays out of the taskbar and Alt+Tab.

## Build and verify

Windows x64, a Rust MSVC toolchain, MSVC build tools and Windows SDK are required
to build. Fetch the locked dependencies once, then verify:

```powershell
cargo fetch --locked
powershell -NoProfile -File .\scripts\verify.ps1
```

Verification runs formatting, 84 headless tests, clippy and a release build.
It does not launch the dragon. The output is `target/release/dragon-rust.exe`.
The static CRT build needs no separate Visual C++ runtime installation.

## Run

Double-click `dragon-rust.exe` and use its menu's Exit to close it. Put the
executable in a writable folder so it can save `dragon-rust.ini` beside itself.
Missing preferences default to Small (190 logical pixels) and Roam. Medium is
260 and Large is 320. No startup task or installer is created.

For an optional bounded trial, `--trial-seconds 300` exits after five minutes
and writes a bounded diagnostic log. `--measure-seconds 1200` exits after twenty
minutes without that trace. Both accept 1–1800 seconds. An open menu pauses the
animation and can delay timed exit.

## Make a portable package

Commit source changes after verification, then run:

```powershell
powershell -NoProfile -File .\scripts\package.ps1
powershell -NoProfile -File .\scripts\test-package.ps1 -Directory .\dist\Dragon-Pet-Rust
```

The scripts create a local folder and a ZIP under `dist/`, verify file hashes,
Windows DLL dependencies and package integrity, and include dependency notices.
They do not launch the pet. Add `-CreateDesktopShortcut` to packaging if you want
a separate **Dragon Pet Rust** Desktop shortcut. Extract the whole ZIP before
running; personal settings, logs and machine-specific shortcuts are excluded.

## Status and limits

Behavior and the packaged application were tested interactively on one Windows
11 laptop. A twenty-minute observation of an earlier build completed without
recorded errors. Other machines, long-term leak freedom and mixed-DPI monitor
transitions have not been established. Windows 10/11 x64 is the intended target.
No Rust/WPF performance comparison is claimed. The portable v0.1.0 package is
available from the release link above.

## License and provenance

Code: MIT, see LICENSE. LICENSE-Fidget retains reference-project notices.
Artwork is user-supplied; its provenance is recorded in assets/ORIGIN.md.
The code license does not grant a separate artwork license. The portable
package includes Cargo dependency license texts under licenses/.
