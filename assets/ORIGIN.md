# Artwork and behavior references

These files were copied without modification from
../Working-Base/prototypes/dragon-pet/assets on 2026-11-27:

- dragon-atlas.png (idle and walking rows of the supplied original atlas)
- dragon-flight.png (first row for wings, second row for airborne mist shooting)
- dragon-pickup-grumpy.png (user-approved separate held pose)
- dragon-sleep.png (original bow/fire/recover and lie-down/wake rows)
- tray-icon.ico (existing packaged version of the user-selected dragon mark)

Visual truth is the supplied WPF artwork. No new artwork was generated. Source
images remain untouched. Runtime crops are derived in memory, preserving aspect
ratio. Pickup follows Pickup.ps1's 512 px decode width and (12,14,482,482) crop;
atlas boundaries use integer divisions as in DragonPet.ps1, including uneven cells.
Runtime pixels with alpha below 24 are cleared to match PointerInput.cs's
hit threshold in a native layered window. The source files remain byte-identical.

The user supplied the art for this project. Its distribution rights should be
confirmed before a public release; the code's MIT license does not establish
the artwork's license.

Behavior was reimplemented from the local WPF DragonPet.ps1, Pickup.ps1,
PointerInput.cs and Gravity.cs (320/220 logical px descent acceleration/speed).
Walking uses 36 logical px/second and 160 ms frames, with the original idle/walk
duration ranges and fixed contact anchor from Gravity.ps1. No Fidget engine,
Tauri shell, frontend, menus or character manager was imported.
LICENSE-Fidget preserves the reference checkout's MIT notice.

Window support selectively reimplements WindowSurfaces.cs and Gravity.cs:
visible frame bounds, foreground occlusion, horizontal carry, slow descent,
and the 350 ms settling interval for a vertically moved support. The new Rust
version keeps the visible top solid while settling instead of ignoring it
throughout that interval, preventing missed landings after small downward moves. Native reads
use EnumWindows and DwmGetWindowAttribute; no reference process is controlled.

Click fire reuses Effects.ps1's fire-only timeline (+0.4 s offset, 1.45 s total),
Set-FlameShape's two cubic curves, nine flames, gradients, flicker, paw-line glow
and orange breath segment. Rust/tiny-skia draws these shapes; no new artwork
or generated flame sprites were introduced. Body art and effects are separate
layers so the fire can remain fully input-transparent.

Rest reimplements Routine.ps1 and Update-Bedtime from Effects.ps1: 4.7-second
warm fire/lie-down sequence, 30–60-second sleep with the final closed-eye pose,
1.2-second reverse-pose wake, and the original 4.8-second/4-logical-px breathing.
Breathing is a runtime foot-pivoted vertical resample, with the displayed alpha
also determining mouse pass-through. No reference art was changed or generated.

Floor-to-window flight selectively reimplements PerchFlight.cs and Perch.ps1:
nearest roomy exposed target, full body headroom, 8 logical px edge margins,
2–4.5-second eased/cubic path, target validity checks and ten-second landing
pause. It reuses the already embedded original flight wing row.
Resize/restore detection selectively follows WindowResizeWatch.cs: geometry
snapshots, three stable seconds, latest target and single consumption. The
user chose this event response to replace Routine.ps1's random 45–90-second
flight schedule. Automatic mist fallback remains outside this phase.

Manual mist travel reimplements Start-MistJump, Update-MistJump and Draw-Mist
from Effects.ps1: seven phases, 6.9-second timeline, blue traveling orb, 22 soft
radial-gradient clouds, power-2.4 entry, invisible relocation and emergence.
The four shooting poses are cropped at runtime from the existing flight atlas's
second row. Rust renders procedural ellipses into the shared input-transparent
effect layer. No new image was generated, copied or modified for this phase.
Coordinates preserve foot contact across pose changes; portal positions are
bounded to the selected monitor work area and effects scale with the pet.
The mist orb uses the inner-mouth landmark (59.5, 254.5) in the flight atlas's
444px first open-mouth cell, relative to that pose's foot and mirrored with it.
Emission waits for that open pose; the reference's guessed canvas offset is
not used because foot-aligned rendering otherwise puts the shot above the head.

Size and Roam / Stay here controls selectively follow Set-PetSize and the menu
actions in DragonPet.ps1. Original logical sizes (190/260/320), center/feet anchor
and reverse wake are retained. The clean app adds its own two-field INI store
beside its executable and does not import WPF/Fidget settings or UI. All sizes
are rendered from the unchanged embedded originals, including the mouth anchor.
