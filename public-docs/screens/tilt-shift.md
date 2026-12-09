```json screen
{"id": "tilt-shift", "title": "Tilt-Shift with its live preview", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "open_sheet", "args": {"sheet": "tilt_shift"}},
           {"ui": "set_control", "args": {"control": "Blur:", "value": 40}},
           {"ui": "wait", "args": {"seconds": 3}}],
 "captures": [{"name": "window", "of": "window"},
              {"name": "sheet", "of": "sheet"}]}
```

## window

The Tilt-Shift dialog open over the editor, which is dimmed behind it. The canvas previews the
blur: the clouds along the top of the photo are smeared soft, while the clouds just above the
rooftops, on either side of the dialog, keep their sharp texture. The dark rooftops fill the lower
half of the photo.

## sheet

The Tilt-Shift dialog: Blur 40 px, Angle 0°, Focus 15% and Transition 25%, each a slider with its
value. A muted note under the sliders says Focus and Transition are percentages of the layer's
height, at any Angle. The Blur Center box shows the whole photo with a cross at its centre and the
sharp band drawn over it: the focus line through the cross, a solid line on either side where Focus
ends, and a dashed line beyond each where Transition reaches the full blur. The note one undo step
sits beside Cancel and Apply.
