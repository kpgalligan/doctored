```json screen
{"id": "canvas-size", "title": "The Canvas Size dialog", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "open_sheet", "args": {"sheet": "canvas_size"}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The Canvas Size dialog. A hint says it grows or trims the canvas without scaling, and that layers
keep their pixels and can be revealed again later. Current size reads 2048 × 1366 px, and Width and
Height hold the same numbers. Below them, a line reads New size: 2048 × 1366 px, and a Relative
checkbox, unchecked, would make Width and Height amounts added to the current size. Below that,
Anchor is a 3 × 3 grid of buttons: the centre one is chosen, and arrows on the other eight point
the way the canvas grows away from it. Extension color is a pop-up showing Transparent, and the
note below it reads "Fills the Background layer only." "max 100 MP" sits at the bottom left,
beside Cancel and Apply.
