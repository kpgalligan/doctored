```json screen
{"id": "recover-unsaved-work", "title": "Recover Unsaved Work", "fixture": "sky", "window": "editor",
 "steps": [{"tool": "new_layer", "args": {"name": "Retouch"}},
           {"ui": "seed_recovery_copy", "args": {"title": "Rooftops"}},
           {"ui": "show_window", "args": {"window": "recovery"}}],
 "captures": [{"name": "recovery", "of": "panel", "panel": "recovery"}]}
```

The Recover Unsaved Work window. A line says recovery copies keep unsaved edits, layers and session
snapshots and are written about every 30 seconds, that Recover Copy opens the chosen copy as a new,
unsaved document and leaves the original file unchanged, and that undo history is not kept. One
copy is listed and chosen: Rooftops, with the date and time it was taken. Refresh and Save Recovery
Now sit at the bottom left, Discard All…, Discard… and Recover Copy, the default button, at the
right.
