# Demo G-code (`/demo`)

Every emulated board sees a second, read-only volume next to its `/sd` card: `/demo`. It holds ready-made G-code for trying the bench, a host program or a control screen without writing a program first.

```
/demo/gcode/<tool-diameter>/<start>/<operation>/<stock>.nc
```

| Level | Values |
| --- | --- |
| tool diameter | `1`, `3`, `5`, `10` (millimetres, flat end mill) |
| start | `center` (work zero at the middle of the stock) or `corner` (work zero at its bottom-left corner); Z zero is always the stock top |
| operation | the table below |
| stock | the shop's stock slug, for example `aluminum-6061-block-100-x-100-x-20`: every material and size the shop sells (planned, not yet orderable stock is left out) |

From a board's console or from a host program: `ls /demo/gcode/3/center/waves`, `play /demo/gcode/3/center/waves/mdf-sheet-300-x-300-x-6.nc`.

## Operations

| Folder | What it does |
| --- | --- |
| `contour` | one cut along the stock outline, tool edge on the edge, in depth passes |
| `surface` | skim the whole top face with parallel passes |
| `holes` | a grid of holes every 10 mm |
| `waves` | a wave-like surface: parallel passes whose depth follows a sine wave |
| `complex` | surface, centre pocket, corner and ring holes, then the outline |
| `pocket` | a pocket in the middle (rectangular; circular on round stock), cleared layer by layer |
| `spiral` | an Archimedean spiral from the centre outwards |
| `hatch` | diagonal parallel passes |
| `peck-holes` | deep holes every 20 mm drilled in pecks |
| `grid-engrave` | a shallow grid with a line every 10 mm |
| `groove` | one groove following the outline, two tool diameters inside the edge |
| `circle-pocket` | a round pocket in the middle made of concentric rings |
| `slot-array` | parallel slots across the stock |
| `cross-hatch` | diagonal passes in both directions |
| `ripples` | concentric rings whose depth follows a sine wave of the radius |

## How it works

- Nothing is generated in advance. Listing a folder makes its entries appear (files are empty placeholders until first read, so a listing shows size 0); opening or `stat`-ing a file generates its G-code and keeps it in a cache shared by all boards (`<fleet folder>/demo/`). The cache is emptied when the generator changes.
- The firmware only reads the cache, through a read-only folder grant. Writing, creating, renaming or removing anything under `/demo` fails. The name `demo` is reserved at the top of the volume: a folder called `demo` on the SD card itself is not reachable by the firmware.
- The tool centre never leaves the stock: paths are inset by the tool radius. When the stock is smaller than the tool, the file says so in its header and cuts nothing. A tube's bore is ignored (the path is that of a solid bar). Wide stock with a small tool gets coarser pass spacing instead of an enormous file (at most about 300 000 lines).
- Spindle speed, feed and depth per pass come from a small per-material table. They are plausible numbers, labelled synthetic in each file's header, not a verified cutting recipe.
- Every board the bench starts has the volume: folder card or FAT32 image card, any number of boards, and the one-board `board-smoke` command.
