```json screen
{"id": "color-range", "title": "The Color Range dialog with a sampled sky colour", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "open_sheet", "args": {"sheet": "color_range"}},
           {"ui": "color_range_sample", "args": {"point": [1353, 157]}},
           {"ui": "wait", "args": {"seconds": 2}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The Color Range dialog after one click on a blue gap between the clouds. The captured photo is on
the left and the coverage preview on the right, where white is selected: the darker blue sky at the
left and top and many of the gaps between the clouds are white, while the bright clouds around the
sun and the rooftops stay black. The readout says 1 color and gives the sampled RGB values 73,
83, 95, with Clear Samples at the right edge. Below are Select set to Sampled Colors and Combine
set to Replace, Tolerance ΔE 20 and Softness 10, the Invert and Localized color clusters
checkboxes and Range %, a note that white selects fully and gray partly, and Cancel and Apply;
the rows Sampled Colors does not use (the L* bounds and Fuzziness) are hidden. A one-line hint at
the top says to click the image to sample a color and Option-click to remove the nearest sample;
the controls' tooltips explain the presets and how Tolerance is measured.
