```json screen
{"id": "color-balance", "title": "The Color Balance dialog", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "open_sheet", "args": {"sheet": "color_balance"}},
           {"ui": "wait", "args": {"seconds": 1}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The Color Balance dialog. Preset reads Default and Tone reads Midtones, above three sliders at
0%: Cyan / Red, Magenta / Green and Yellow / Blue, each with its two colours named under the ends
of its track. Preserve Luminosity is checked, and a note under it says what it changes and that,
with it off, opposite pushes in Shadows and Highlights can cancel out. The note one undo step sits
beside Cancel and Apply.
