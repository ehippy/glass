# Mirror internal mount

`mirror_mount.scad` is a printable tray for the reSpeaker XVF3800 core board (the mic
processing board; the mic strip itself is mounted elsewhere) on the Mirror's panel back.

The tray lies flat on the panel. The board lies landscape with its USB-C edge facing down, centered
under the top-left standoff and tucked just below its sleeve, which leaves the room under
it for the USB plug. A 14 mm sleeve (4.5 mm bore, 8 mm across) shrouds that whole standoff, and a bolt
down the sleeve into the standoff, with a washer on the rim, pinches the tray to the panel. The tray's top
edge presses against the inside of the top lip on both sides of it, which stops it
rotating. An arm along the lip carries a bracket
for the panel-mount USB-C jack at the USB hole. A second sleeve sits on the bottom standoff, on an arm from the board's lower-right hole, and a brace runs from the USB bracket's right end around the camera opening's right side down to that sleeve, to stop the jack wiggling.
Its bore is round and tight like the top-left one. Its position comes from the ruler
triangle (+/-2-3 mm); if it won't drop on, `bc_slot` slots it along the line from the
top-left standoff (`use_bc = false` drops it).
`bottom_press = true` a rail pressed on the enclosure bottom, and `use_hook = true` a tab
through another lip slot (measure the slot first). Nothing covers the round camera opening
or the square Wi-Fi window.

The part is about 125 x 64 mm with a flat underside: print it face down on the P1S, no
supports. The board sits on 6 mm bosses, 9 mm off the panel, held by four nylon M3 bolts
down through the board and bosses into M3 nuts trapped in hex pockets on the tray's
underside. The two bottom bosses are 2 mm taller (`core_boss_lift`), so the board tips up
at the bottom (about 2.6 degrees) and the incoming USB-C plug isn't pressed against the panel. All four boss tops are cut to that slope, so the board sits flat on each: **M3 x 10** in the top
two, **M3 x 12** in the bottom two. Put the nuts in before the tray goes on the panel; a longer bolt would poke
out underneath. The lip-side bottom edge is
chamfered 2 mm to clear the lip's bend.

## USB-C jack bracket

The jack's flange (6.6 mm deep) sits straight against the inside of the lip, so its port is
right in the USB hole with nothing printed in front of it. A 3 mm bracket sits behind the
flange, with a U-slot open at the top for the plug backing (13 x 8 mm). Two **M4** screws
(about 8 mm) go in from the bracket's back, through it, into the flange's bolt receivers,
16.25 mm apart. The 4.5 mm holes break into the slot's sides by about 0.9 mm, so put a
washer under each head to spread the load onto the bracket. The bracket stops 0.5 mm under the flange's top edge.

The mic ribbon shares the USB hole: the jack sits 3 mm off the hole's center, away from the
glass (`usb_shift`; 4 was asked, but in a 9 mm hole that puts the plug's metal shell 0.7 mm into
the hole's far edge, while 3 leaves it 0.3 mm). That leaves a 4 mm strip on the glass side of
the hole for the ribbon, which runs down past the flange and through a 14 mm slot in the
bracket under the jack (`usb_rib_w`). The bracket now stands 20.5 mm off the panel, and its
right end reaches only 0.5 mm past the flange (`usb_margin_r`), clear of the mic wedge's tab
in the slot above it.

Check before printing: the flange's height (`usb_flange`, 7 from a photo, though the
backing is 8).

**Fitting:** screw the jack to its bracket on the bench. Drop the sleeve (an open tube, 4.5 mm
bore) over the standoff, check the top edge and the jack's flange meet the lip, then put a
washer wider than 8 mm on the rim and bolt straight down the tube into the standoff. The
bolt drops 5 mm before it reaches the standoff, so give it about 10 mm of length.

Render: `openscad -o mount.stl -D show_ghosts=false mirror_mount.scad`. The console echoes
where the board sits, the gaps to both openings, and the footprint. The render fails if the
tray would reach past the enclosure bottom, come within `open_clr` of either opening, hit
the tab on the bottom lip (when `tab_h` is set), cover the sleeve, leave the sleeve lower
than the standoff, sit the sleeve over the MIC ribbon, or overflow the bed.

## Coordinates

Looking at the panel back with the top lip up: x right, y up, y = 0 at the inside face of
the top lip, x = 0 at the top-left standoff, z = 0 at the panel surface, +z away from it.

## What is measured

- Standoff triangle (wooden ruler, +/-2-3 mm): top-left to bottom 95, top-right to bottom
  123, top-left to top-right 185 (least certain). Top-left standoff 7.5 mm below the lip (test prints),
  top-right 12 mm below. The bottom standoff lands at about (75, -68.6): the triangle's answer plus `bc_nudge`, the test-print correction.
- Enclosure: 82 mm from the lip to the bottom, inside (84 by ruler was 1-2 mm too tall).
- USB hole in the top lip, where the jack and the mic ribbon go: 12 mm wide starting 69 mm right of the
  top-left standoff, 9 mm deep starting 10 mm off the panel. The jack bracket sits
  1 mm further right than that, from the test print.
- Core board (Seeed's STEP model, `reSpeaker_xvf3800_flex_Separate.step`): 70.5 x 52.2 mm,
  M3 holes 62.5 x 44.2 mm, each 4 mm in from the edges. The USB-C receptacle sits on the
  bottom edge, about 6 mm left to 3 mm right of the hole pattern's center.

## Taken from photos (+/-5 mm)

- Round camera opening: center (69, -39), radius 19.
- Square Wi-Fi window: x 119 to 174, y -45 to -2.
- Board landscape. Its hole pattern sits 11 mm right of the
  top-left standoff so the MIC ribbon (connector about -8 to +9 mm from the board's
  center) rises clear of the sleeve; the render stops if the sleeve is over it.
- A black tab on the bottom lip at about x -29 to -15, y -80 to -70, under the board's
  lower-left corner.

## Still to measure

1. **Standoff height and thread** (`so_h` guessed 9, `screw_d`). Try M2, M2.5 and M3
   screws in a bore.
2. **The black tab** on the bottom lip: if it is really under the tray, set `tab_lo`,
   `tab_hi` and `tab_h` and the render will say whether it clashes.
3. Board outline from Seeed's DXF/STEP (`core_margin`).
4. The lip's depth: the jack bracket stands 17.5 mm off the panel and must not pass it.
5. Clearance from the panel surface to the rear cover: the board's underside is 9 mm off
   the panel and the sleeve top with its bolt about 16 mm, plus the tallest parts on the
   board (the audio jack).
6. `enc_h` to the half millimetre, only if `bottom_press` is wanted.

A quick first print with `plate_t = 1.2` and `core_boss_h = 0` checks the lip, sleeve and
jack bracket fit for a few grams.

## Camera at the camera opening

`use_cam` adds a pedestal for the Arducam camera (UC-D53 Rev.B USB board), centered on the
round camera opening. Measured: mounting holes 28 mm square, 8 mm from the lens front to the
board's back. From two photos: a 31 mm square board with the lens module centered (the two
inner holes are symmetric about it); a ribbon connector, a 4-pin header and solder blobs
standing proud on the front; and USB on a side-entry 4-pin connector (JST-GH style) on the
back, beside one corner hole, its plug going in from the board's edge. Assumed: a 1.6 mm
board (so the lens stands 6.4 mm proud) and 4.5 mm for the connector.

The mount is a skeleton: four posts at the board's corner holes (9 mm for M2.5, 7 mm for M2),
standing the lens tip 0.5 mm off the panel (`cam_tip`). Their feet stand on a tray-level square (5 mm bars) round the lens,
and three 6 mm arms run from its sides to the tray: the ring's right bar, the brace, and the bar
to the bottom sleeve. Only the posts touch the board. `cam_bolt = 2.5` (the default) takes M2.5
screws, which pass the board's holes as drilled (tested). `cam_bolt = 2` goes back to M2.
It all prints flat with the tray, no supports, and everything is behind the lens tip, out of the
camera's view.

`cam_rot = 180` points the USB plug right, over the brace, into the open space toward the
Wi-Fi window; the render checks the plug against the sound board, the bottom sleeve and the
lip's USB jack (pointing it left or down hits them). Rotate the image in software to suit.
`cam_rot = 270` points the plug up, toward the top lip, for a portrait picture (the image
rotated 90 in software): it passes the checks, but the plug ends just short of the tray's
rail along the lip, so its cable has to bend up over the rail.

**Tilt.** The Mirror leans back about 5 degrees, and even upright the camera looked high (a
2026-11-23 photo was half ceiling), so `cam_tilt = 15` turns it 15 degrees down, pivoting on the
lens: the board's top edge comes toward the panel and the lens tip rises to 1.9 mm so the lens's
top edge keeps `cam_tip`. The posts lean with it, so their tops sit square under the board, and
their feet are trimmed flat at the tray (top pair about 4.5 mm tall, bottom pair 11.7 mm). Each
post has a hex pocket for an M2.5 nut, open underneath like the flat version: drop the nuts in
before the tray goes down, and the panel keeps them in. The screws go in from the board's back and
pull the nuts up to the pocket tops. The short top posts take M2.5 x 5 (1.3 mm of plastic over
the nut), the tall bottom ones M2.5 x 12 (`cam_len` picks the longest standard length whose tip
stays 0.5 mm off the panel; each pocket's top sits so the screw just runs through its nut). The leaning posts print without supports at this angle.
`cam_tilt = 0` gives the original flat pedestal, with M2.5 x 8 screws.

To be measured: the camera opening's center and diameter (`cam_c`, `cam_r`, still photo
estimates; the lens is centered on `cam_c`), and the lens's offset from the hole pattern's
center if it isn't centered.

## Mic array mount (`mic_mount.scad`)

A small solid 45 degree wedge that sits tight on the Mirror's top and carries the linear mic
board (110 x 11 mm, M3 holes 62.5 apart on its centerline, from Seeed's STEP). The top has two
slots (10 x 2-3 mm, 46.5 mm between their inner edges) and a middle hole between them, 15.6 mm
from the left slot's center (photo against a ruler, `mid_off`), with the lip's USB-C jack right
under it.

As built, the board is centered over the middle hole. The block behind the face opens right
through over it, 13.4 mm wide, so the USB-C plug comes down into the jack, and the mic ribbon
runs from the board's top edge down the hole's glass-side strip beside it (see the USB-C jack
bracket above); only the 45 degree face carries across the opening. Tabs go in both slots, each
locked by a nylon M3 x 8 across it, 4.65 mm under the top, its nut's flat and its head's rim
pressing up under the steel on either side of the slot. The left tab (nearer the USB hole) is
trimmed to 8 mm on its inner end, so it stays 0.5 mm clear of the jack's flange and bracket
inside (`usb_keep`). An overlap check of the wedge, bolts and ribbon against the tray, the
sound board, the jack and the camera, and of the plug against the wedge and board, finds
nothing. (`ribbon_slot = true` is the earlier layout: the board over the right slot, the ribbon
down that slot beside a thin tab, locked through a printed shim.)

The 45 degree face and the board sit 10 mm toward the room from the slots (`fwd`). Behind the
face, a flat-topped block 9 mm tall (`back_h`, under the board's top edge so it hides behind
the board) reaches back to the tab; its upright back, flush with the tab, is the flat face it
prints on. The board lies at 45 degrees on two 2 mm pads,
its low edge 0.75 mm off the top and its high edge 9.6 mm up (slid down the face, `board_gap`); the wedge is shorter than the
board and sits behind it, so from the front only the board shows.

The mics are bottom-port: they listen through holes in the PCB, so the bare side faces the
room, and the parts (1.4 mm tall at most) and FPC connector face the wedge, in the 2 mm gap
the pads leave. The ribbon runs in that gap, off the top edge and down the passage into the right slot. Ruthex RX-M3Sx4.0
heat-set inserts (4 mm long) melt into 4.0 mm holes, exactly 4 mm deep (0.4 mm of plastic under them), flush with the 8 mm pads'
tops; M3 x 5 screws (nylon is fine) go through the board into them. `insert = false` makes
2.6 mm pilot holes for steel M3 screws instead.

Print it lying on its back, the 9 mm flat back and the tab on the bed: no supports. To be measured:
`hole_w`, the slots' size across the edge (2.5 by eye), and the middle hole's place
(`mid_off` along the edge, `mid_y` across it; from photos).
