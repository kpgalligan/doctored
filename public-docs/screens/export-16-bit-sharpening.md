```json screen
{"id": "export-16-bit-sharpening", "title": "Export at 16 bits with output sharpening", "fixture": "sky",
 "window": "editor",
 "steps": [{"tool": "convert_precision", "args": {"mode": "rgba16", "flatten": true}},
           {"ui": "open_sheet", "args": {"sheet": "export_png"}},
           {"ui": "choose_popup_item", "args": {"title": "16-bit"}},
           {"ui": "set_control", "args": {"control": "export.sharpen", "value": true}},
           {"ui": "wait", "args": {"seconds": 3}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The Export as PNG sheet on a 16-bit document, opened from File ▸ Export As ▸ PNG…. Under the
preview the encoded size, 22.4 MB, is in bold, above 2048×1366 px · 16-bit. A Bit depth row appears
that an 8-bit document does not have, set to 16-bit; the Dither row applies only at 8 bits, so it is
hidden. PNG takes no quality, so there is no Quality row. Output sharpening is on, so its Method,
Unsharp Mask, and its Radius 1, Amount 0.8 and Threshold 0.02 fields are shown.
