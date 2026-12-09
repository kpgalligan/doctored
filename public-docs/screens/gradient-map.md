```json screen
{"id": "gradient-map", "title": "The Gradient Map dialog", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "open_sheet", "args": {"sheet": "gradient_map"}},
           {"ui": "wait", "args": {"seconds": 1}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The Gradient Map dialog. Under a Preset menu reading Default is a bar that runs from black to
white. Below the bar is the stop track, with a black stop at its left end, the chosen one, and a
white stop at its right; small diamonds above the bar and in the track mark the midpoint. Below
the track, Gradient reads Black → White, Method reads Classic and Smoothness 0%, then Reverse,
unchecked, and Dither, checked. Under Selected stop are Position 0%, Opacity 100% and a black
Color swatch; under Selected diamond is an empty Midpoint field beside the hint select a diamond.
The note document-space colors · 1 undo sits beside Cancel and Apply.
