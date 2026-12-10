```json screen
{"id": "hdr-toning", "title": "The HDR Toning dialog on a 32-bit document", "fixture": "sky", "window": "editor",
 "steps": [{"tool": "convert_precision", "args": {"mode": "rgba32", "structure": "preserve"}},
           {"ui": "open_sheet", "args": {"sheet": "hdr_toning"}},
           {"ui": "wait", "args": {"seconds": 4}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The HDR Toning dialog for a 32-bit document, in two columns. A one-line hint at the top says that
it tone maps the document's composite into an 8- or 16-bit image and flattens it. Preset reads
Default, with the line Local Adaptation at its defaults under it, and Method reads Local
Adaptation. Under Edge Glow are Radius 16 px, Strength 0.52 and Smooth edges, unchecked; under
Tone and Detail, Gamma 1.00, Exposure +0.00 and Detail +30%; then Mode reads 16 Bits/Channel, above
the line The 32-bit document becomes 16 bits per channel. The right column holds Advanced, with
Shadow, Highlight and Vibrance at +0% and Saturation at +20%, and Toning Curve and Histogram, a
straight diagonal curve over the image's histogram. The note flattens · one undo step sits at the
bottom left, and Cancel and OK at the bottom right.
