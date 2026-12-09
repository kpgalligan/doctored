```json screen
{"id": "tool-rail", "title": "The tool rail", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "select_tool", "args": {"tool": "lasso"}},
           {"ui": "select_tool", "args": {"tool": "brush"}}],
 "captures": [{"name": "rail", "of": "view", "view": "tool_rail"}]}
```

The tool rail, a narrow column of thirteen tool slots with the colour swatches at its foot. From
the top: the selection slot, which shows the dotted polygon of the Polygonal Lasso because that was
the member last used, then Crop, Move, Brush, the healing slot, the toning slot, Fill, Gradient,
the shapes, the Pen, Text, the Eyedropper slot and Zoom. A small triangle in the lower right corner
marks each slot that holds more than one tool. The Brush slot is the chosen one, with a tinted fill
and a blue ring. Below an empty stretch, the black foreground swatch overlaps the white background
swatch, with the swap arrows at its upper right and the small default-colours squares at its lower
left.
