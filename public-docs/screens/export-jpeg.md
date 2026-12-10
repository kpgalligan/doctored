```json screen
{"id": "export-jpeg", "title": "The Export sheet with JPEG", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "open_sheet", "args": {"sheet": "export_jpeg"}},
           {"ui": "wait", "args": {"seconds": 2}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The Export as JPEG sheet, opened from File ▸ Export As ▸ JPEG…. A hint says the preview is decoded
from the bytes that will be written, so the file is exactly what you see, and that the document is
not changed. On the left is the preview of the photo with the encoded size, 269 KB, in bold under
it and 2048×1366 px · 8-bit below that. On the right, in order: Quality 90; Size Original size;
Profile Document profile; Output sharpening off; Embed colour profile on; Strip capture metadata
off; Metadata policy None; Preset None. Save Preset… and Manage… sit at the bottom left, and Cancel
and Export… at the bottom right. There is no Format
row, and the rows that do not apply are hidden: the Value and Resample rows until a size is chosen,
Intent and Black point compensation while the Document profile is chosen, and the sharpening fields
while Output sharpening is off.
