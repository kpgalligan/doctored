```json screen
{"id": "lens-correction", "title": "Lens Correction with its alignment grid", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "open_sheet", "args": {"sheet": "lens_correction"}},
           {"ui": "wait", "args": {"seconds": 2}}],
 "captures": [{"name": "window", "of": "window"},
              {"name": "sheet", "of": "sheet"}]}
```

## window

The Lens Correction dialog open over the editor, which is dimmed behind it. A grid of thin lines
in square cells is drawn across the photo, plainest over the sky: the alignment grid Show grid
draws on the canvas while the dialog is open.

## sheet

The Lens Correction dialog, its sliders under five headings: Distortion (Distortion at +0, its
ends marked Fix Pincushion and Fix Barrel), Chromatic Aberration (Red/Cyan and Blue/Yellow at
+0), Vignette (Vignette at +0 between Darken and Lighten, Midpoint at 50), Perspective (Vertical
at +0 between Widen Top and Widen Bottom, Horizontal at +0 between Widen Left and Widen Right)
and Transform (Angle 0.0° between Clockwise and Counterclockwise, Scale 100%). Each slider's
value is an editable field beside it. Auto scale is unchecked, Lens Profile reads None, with the
line No lens profile. under it, and Show grid is checked. The note one undo step sits beside
Cancel and Apply.
