```json screen
{"id": "hue-saturation", "title": "The Hue/Saturation dialog", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "open_sheet", "args": {"sheet": "hue_saturation"}},
           {"ui": "wait", "args": {"seconds": 1}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The Hue/Saturation dialog. Preset reads Default and Range reads Master, above the hue strip: the
spectrum, and under it the same spectrum after the adjustment. Below are Hue at 0°, Saturation at
0% and Lightness at 0%, each a slider with its value, then the Colorize checkbox, Center, Inner and
Falloff shown greyed with "—" (Master has no band to place), and the Targeted adjustment
checkbox; both checkboxes are off. The note one undo step sits beside Cancel and Apply.
