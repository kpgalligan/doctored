```json screen
{"id": "export-jpeg", "title": "The Export sheet with JPEG", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "open_sheet", "args": {"sheet": "export_jpeg"}},
           {"ui": "wait", "args": {"seconds": 2}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The Export as JPEG sheet, opened from File ▸ Export As ▸ JPEG…. A hint says the preview is decoded
from the bytes that will be written, so the file is exactly what you see, and that the document is
not changed. On the left is the preview of the photo with a status line under it: 2048×1366 px ·
8-bit · 269 KB encoded. On the right, in order: Quality 90; Size Original size; Profile Document
profile; Output sharpening off; Embed colour profile on; Strip capture metadata off; Metadata policy
Custom; Preset Custom; then Save Preset… and Manage…, above Cancel and Export…. There is no Format
row, and the rows that do not apply are hidden: the Value and Resample rows until a size is chosen,
Intent and Black point compensation while the Document profile is chosen, and the sharpening fields
while Output sharpening is off.
