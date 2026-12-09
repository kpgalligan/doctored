```json screen
{"id": "warp-dialog", "title": "The Warp dialog reopened on a stored warp", "fixture": "sky", "window": "editor",
 "steps": [{"tool": "warp_layer", "args": {"operation": "set", "layer": 0, "target": "pixels", "columns": 3, "rows": 3,
            "filter": "bicubic", "displacements": [[0, 0], [0, 0], [0, 0], [0, 0], [0, -160], [0, 0], [0, 0], [0, 0], [0, 0]]}},
           {"ui": "wait", "args": {"seconds": 2}},
           {"ui": "open_sheet", "args": {"sheet": "warp"}},
           {"ui": "set_control", "args": {"control": "warp-node", "value": 4}},
           {"ui": "wait", "args": {"seconds": 0.5}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The Warp dialog reopened on a warp stored with the layer. The hint says that it bends the layer or
its mask by moving the nodes of a grid, and that the warp stays with the layer and can be reopened to
change or remove it. Target is Pixels, Columns 3 and Rows 3, and Node is set to Row 2, Column 2
(moved), the centre of the grid, whose Move X reads 0.0 and Move Y -160.0; Sampler is Bicubic. Under
them are Reset Nodes, Remove Warp and Bake Warp, a note that Move X and Move Y shift the chosen node
in canvas pixels and that changing Columns or Rows clears the moved nodes, and Cancel and Apply.
