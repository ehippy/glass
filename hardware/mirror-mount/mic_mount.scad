// Mic array mount: a small solid 45 degree wedge on top of the Mirror that carries the
// reSpeaker XVF3800 linear mic board (110 x 11 mm), kept as low and as hidden as it can be.
//
// The wedge sits flat and tight on the Mirror's top, with two tabs down into the holes there;
// a nylon M3 bolt across each tab, its nut's flat and its head's rim under the steel, locks them in
// (46.5 mm between them). It is shorter than the board and no taller than the board's own slope, so
// from the front only the board shows. The board lies straight on the 45 degree face, bare
// side out: the mics are bottom-port (IM69D130) and listen through holes in the PCB from
// that side. A shallow pocket in the face takes the parts on the board's back (1.4 mm tall
// at most, per Seeed's STEP) and the ribbon in its connector; the pocket runs off the face's
// top edge, so the ribbon leaves behind the wedge, out of sight. Two pads around the
// screw holes carry the board. Ruthex RX-M3Sx4.0 heat-set inserts (4 mm long) melt into the
// pads, flush with their tops, and M3 x 5 screws (nylon is fine) go through the board into them.
// `insert = false` makes plain pilot holes for steel M3 screws that cut their own thread.
//
// ribbon_slot (the build): the board is centered over the Mirror's far slot, and the mic ribbon
// goes down that slot in front of a thin locating tab, through a passage in the block behind the
// face; the middle hole beside it stays clear for the USB-C jack under it, and the near slot,
// past the board's end, goes unused. That tab has no lock bolt (it would pinch the ribbon): hold
// the wedge down with a strip of VHB tape. Without ribbon_slot, the board centers over the
// middle hole and both slots take bolted tabs. The face sits fwd mm toward
// the room from the slots; a flat-topped block behind it reaches back to the tabs, and its
// upright back, flush with the tabs, is the flat face to print on.
//
// Coordinates: x along the Mirror's top edge (0 at the board's center), y from the
// wedge's back (0) toward the room, z up from the Mirror's top.
//
// Print it lying on its back (the upright back, 9 mm tall, with the tabs, on the bed): the face,
// the pocket and the insert holes all come out at 45 degrees, no supports.

/* [Holes in the Mirror's top: measured] */
hole_gap   = 46.5;   // between the holes' inner edges (46-47 measured)
hole_l     = 10;     // along the edge
hole_pitch = hole_gap + hole_l;   // center to center
mid_off    = 15.6;   // the middle hole's center, right of the left slot's center (photo against a ruler: MEASURE)
mid_w      = 13.6;   // the middle hole's width along the edge (photo)
use_far_tab = true;  // the far slot is 40.9 mm from the board's center, still behind the board
mid_side   = 1;      // the side (+x or -x) of the slot the middle hole sits near (test fit: the first guess, -x, was backwards)
slots_x    = [mid_side*mid_off, -mid_side*(hole_pitch - mid_off)];   // the two slots' centers, from the middle hole
// ribbon_slot: the board centers over the far slot instead, and the mic ribbon goes down that slot
// beside a thin tab (the middle hole stays clear for the USB-C jack under it; the near slot is past the board)
ribbon_slot = false; // false (the build): the board centers over the middle hole; the ribbon goes down it beside the
                      // USB-C plug, and bolted tabs go in both slots
rib_tab_t  = 2.0;    // the tab sharing the slot with the ribbon, flush with the slot's wall side; the ribbon passes in front
// it is locked by an M3 x 8 low across it, through a printed shim (mic_shim.stl) on the wall side: the
// shim's top presses up under the steel behind the slot, and its lips hug the tab's side edges so it cannot
// turn. Its round 3.4 mm hole (and the tab's) leave the 3 mm bolt a little play: push the shim up snug, then tighten.
// The nut, flat up on the room side, sits well under the steel: the ribbon comes down the slot, turns
// toward the room in the gap over the nut, and drops down past it, never pierced or pinched.
rib_tab_len = 12;    // the ribbon tab reaches deeper, to carry the low bolt
rl_z       = -7;     // the bolt's axis, below the Mirror's top
rl_nut_af  = 5.5;    // M3 nut across flats
shim_t     = 3;      // the shim, front to back: the bolt head bears on its back
shim_clr   = 0.2;    // the shim's lips round the tab's edges
shim_lip   = 1.6;    // lip wall
rib_slot   = 1;      // which slot takes the ribbon and the board's center: 1, the far (right) one; 0, the near (left) one
center_x   = ribbon_slot ? slots_x[rib_slot] : 0;                   // the board's center, from the middle hole
slots_b    = [for (x = slots_x) x - center_x];                      // the slots, from the board's center
mid_b      = -center_x;                                             // the middle hole, from the board's center
tab_x      = ribbon_slot ? [slots_b[rib_slot]] : use_far_tab ? slots_b : [slots_b[0]];   // the tabs' centers
usb_keep   = [-13.5, 12];   // the lip's USB jack flange and bracket inside, along the edge from the middle hole's
                            // center (from mirror_mount.scad): a tab next to it is trimmed to stay 0.5 mm clear
mid_y      = [2, 10];  // the middle hole across the edge, from the slots' back edge (photo guess: MEASURE)
hole_w     = 2.5;    // across the edge (2-3 by eye: MEASURE)
tab_len_  = 10;      // how far the tabs go down into the holes (the ribbon tab: rib_tab_len)
tab_len    = ribbon_slot ? rib_tab_len : tab_len_;
tab_clr    = 0.15;   // clearance each side in the holes: tight
top_t      = 2;      // the Mirror's top at the holes: two steel layers, about 1 mm each (MEASURE)
lock_d     = 3;      // the bolt across each tab: nylon M3 x 8, with a nylon nut
lock_nut_af = 5.5;   // M3 nut across flats: a flat of the nut, and the bolt head's rim, bear on the steel's underside
lock_hole  = 3.4;    // the bolt's clearance hole through the tab
shim_low   = lock_hole/2 + 2;   // the shim reaches this far below the bolt's axis: 2 mm of plastic under its hole
lock_play  = 0.1;    // gap between the nut and the steel's underside when the wedge sits down
// the cross hole's center: with the bolt resting on the hole's bottom, the nut's top flat sits
// lock_play under the steel, which also stops the nut turning while the bolt is tightened
lock_z     = -(top_t + lock_play + lock_nut_af/2) + (lock_hole - lock_d)/2;
rl_gap     = -(rl_z + rl_nut_af/2) - top_t;   // room between the nut's top flat and the steel, for the ribbon to turn over it
// The tabs are flush with the foot's back, which lines up with the slots' back edges; printed
// on its back, each tab lies flat on the bed.

/* [Wedge] */
leg   = 11;          // the face's corners; the face is leg * 1.41 = 15.6 long. 11 keeps 0.9 mm round the insert holes
fwd    = 10;         // the wedge and the board sit this far toward the room from the slots' back edges
back_h = 9;          // the block behind the face, from the tabs forward: its back is the flat face to print on,
                     // its top stays under the board's top edge (10.4) so it hides behind the board
pass_w = 13.4;       // the opening over the middle hole, along the edge: the USB-C plug (12.4 wide) comes down it, and the ribbon beside it
pass_y = 2;          // the passage runs from here (behind it, a spine along the tabs) to the face, through the block
pocket_d = 2;        // pocket under the board for its parts and the ribbon in its connector
pad_d    = 8;        // pads around the screw holes that carry the board: 2 mm of wall round the insert

/* [Mic board: Seeed's STEP] */
mic_l     = 110;
mic_w     = 11;
mic_t     = 1.5;
mic_hx    = 62.5;    // M3 holes, on the board's centerline
mic_ports = [-49.5, -16.5, 16.5, 49.5];   // mic sound holes along the board, from its center
insert    = true;    // Ruthex RX-M3Sx4.0 heat-set inserts; false: pilot holes for self-threading steel screws
insert_l  = 4;       // insert length
pilot_d   = insert ? 4.0 : 2.6;   // Ruthex's hole for M3 inserts: 4.0
screw_depth = insert ? insert_l : 5; // hole depth below the pad top: exactly the insert, so the board can sit low
board_gap = 0.75;    // the board's low edge above the Mirror's top: the board, its pads and holes slide down the face for it

show_ghosts = true;
$fn = 48;

tab_t  = ribbon_slot ? rib_tab_t : hole_w - 2*tab_clr;
// each tab's ends along the edge, trimmed clear of the USB jack's keep-out (in the middle hole's frame: x + center_x)
function tab_ends(x) = let(lo = x - (hole_l - 2*tab_clr)/2, hi = x + (hole_l - 2*tab_clr)/2,
                           klo = usb_keep[0] - center_x - 0.5, khi = usb_keep[1] - center_x + 0.5)
  (lo < khi && lo > klo) ? [khi, hi] : (hi > klo && hi < khi) ? [lo, klo] : [lo, hi];
tab_sp = [for (x = tab_x) tab_ends(x)];               // [lo, hi] per tab
tab_cx = [for (e = tab_sp) (e[0] + e[1])/2];          // each tab's middle, where its lock bolt goes
lock_x = ribbon_slot ? [] : tab_cx;  // the two-sided lock bolts (nut and head both under the steel); the ribbon tab gets rl_ instead
// the ribbon's path as [y, z] points: off the board's top edge, down the slot in front of the tab,
// toward the room in the gap over the lock nut, then down
rib_path = [[[fwd + 1.5, back_h + 0.3], [tab_t + 0.05, back_h - 0.5]], [[tab_t + 0.05, back_h - 0.5], [tab_t + 0.05, -top_t - 1]],
            [[tab_t + 0.05, -top_t - 1], [tab_t + 0.3 + 2.4 + 1.5, -top_t - 1]], [[tab_t + 0.3 + 2.4 + 1.5, -top_t - 1], [tab_t + 0.3 + 2.4 + 1.5, -20]]];
pass_cx = ribbon_slot ? slots_b[rib_slot] : mid_b;          // the cable passage: over the ribbon's slot, or the middle hole
pass_wx = ribbon_slot ? hole_l : pass_w;
pass_y0 = ribbon_slot ? tab_t : -1;                  // in the slot, the passage starts at the tab's front face; over the
                                                      // middle hole it opens right through the back, for the plug
tab_wx = hole_l - 2*tab_clr;
// the wedge runs from past the left pad to past the farthest tab or pad, inside the board's ends
wx0 = min(-mic_hx/2 - pad_d/2, min(tab_x) - tab_wx/2) - 1.5;
wx1 = max( mic_hx/2 + pad_d/2, max(tab_x) + tab_wx/2) + 1.5;
// the board's center on the face: the face's middle, slid down the slope so the board's low edge sits board_gap up
board_slide = (leg/2 - (mic_w/2)*sin(45) - board_gap)/sin(45);
face_c = [fwd + leg/2 + board_slide*sin(45), leg/2 - board_slide*sin(45)];   // in (y, z), on the face's plane
face_l = leg*sqrt(2);

// a frame on the face: origin at the face's middle, z out of the face, y up the slope
module on_face() translate([0, face_c[0], face_c[1]]) rotate([-45, 0, 0]) children();

module mount() difference() {
  union() {
    // the solid wedge, extruded along x
    // the solid wedge, extruded along x: the 45 degree face in front, a flat-topped block behind it back to the tabs
    translate([wx0, 0, 0]) rotate([90, 0, 90]) linear_extrude(wx1 - wx0)
      polygon([[0, 0], [fwd + leg, 0], [fwd + leg - back_h, back_h], [0, back_h]]);
    // tabs down into the Mirror's holes
    for (e = tab_sp) let(w = e[1] - e[0])
      // a tongue with a fully rounded tip, so it finds its way into the slot
      translate([(e[0] + e[1])/2, 0, 0]) hull() {
        translate([-w/2, 0, -tab_len + w/2]) cube([w, tab_t, tab_len - w/2 + 0.01]);
        translate([0, 0, -tab_len + w/2]) rotate([-90, 0, 0]) cylinder(d = w, h = tab_t);
      }
  }
  // cross holes for the bolts that lock the tabs under the steel
  for (x = lock_x) translate([x, -1, lock_z]) rotate([-90, 0, 0]) cylinder(d = lock_hole, h = tab_t + 2);
  // the ribbon tab's lock bolt hole
  if (ribbon_slot) for (x = tab_x) translate([x, -1, rl_z]) rotate([-90, 0, 0]) cylinder(d = lock_hole, h = tab_t + 2);
  // the cable passage: through the block behind the face, the back spine kept
  translate([pass_cx - pass_wx/2, pass_y0, -1]) cube([pass_wx, fwd + leg - back_h - pass_y0, leg + 2]);
  // with the board over the ribbon's slot, the block stops short of the middle hole, clear for the USB-C plug
  if (ribbon_slot) translate([mid_b - mid_w/2 - 0.3 - (abs(mid_b) > 30 && mid_b < 0 ? 20 : 0), -1, -1])
    cube([mid_w + 0.6 + (abs(mid_b) > 30 ? 20 : 0), mid_y[1] + 0.5 + 1, leg + 2]);
  on_face() {
    // the pocket, running off both of the face's edges, leaving the pads around the screws
    difference() {
      translate([wx0 - 1, -face_l, -pocket_d]) cube([wx1 - wx0 + 2, 2*face_l, pocket_d + 1]);
      for (s = [-1, 1]) translate([s*mic_hx/2, 0, -pocket_d - 1]) cylinder(d = pad_d, h = pocket_d + 2);
    }
    for (s = [-1, 1]) translate([s*mic_hx/2, 0, -screw_depth]) cylinder(d = pilot_d, h = screw_depth + 1);
  }
}

// The shim, as assembled: behind the ribbon tab, its top against the steel's underside.
module shim() {
  w = tab_wx + 2*(shim_clr + shim_lip);
  translate([tab_x[0], 0, 0]) difference() {
    union() {
      translate([-w/2, -shim_t, rl_z - shim_low]) cube([w, shim_t, -top_t - (rl_z - shim_low)]);
      // lips round the tab's side edges, short of the ribbon's side of the tab
      for (sx = [-1, 1]) translate([sx > 0 ? tab_wx/2 + shim_clr : -w/2, -0.01, rl_z - shim_low])
        cube([shim_lip, tab_t - 0.3 + 0.01, -top_t - (rl_z - shim_low)]);
    }
    // the bolt hole
    translate([0, -shim_t - 1, rl_z]) rotate([-90, 0, 0]) cylinder(d = lock_hole, h = shim_t + 2);
  }
}

module ghosts() {
  if (ribbon_slot) %shim();
  on_face() {
    %translate([-mic_l/2, -mic_w/2, 0]) cube([mic_l, mic_w, mic_t]);
    %for (p = mic_ports) translate([p, 0, mic_t]) cylinder(d = 3, h = 0.3);
  }
  for (x = lock_x) %translate([x, -3, -top_t - lock_play - lock_nut_af/2]) rotate([-90, 0, 0]) {
    cylinder(d = lock_d, h = tab_t + 6);
    translate([0, 0, 0.5]) cylinder(d = lock_nut_af/cos(30), h = 2.4, $fn = 6);   // nut, flat up (a $fn = 6 corner points along x)
  }
  // the Mirror's top, with its holes
  // the ribbon: down the slot in front of the tab, then toward the room over the nut, then down
  if (ribbon_slot) %for (seg = rib_path) hull() for (p = seg) translate([pass_cx - 4.5, p[0], p[1]]) cube([9, 0.2, 0.2]);
  // the ribbon tab's lock: M3 x 8, head on the shim's back, nut flat up on the room side
  if (ribbon_slot) for (x = tab_x) %translate([x, 0, rl_z]) {
    rotate([90, 0, 0]) translate([0, 0, shim_t]) cylinder(d = 5.5, h = 1.9);
    rotate([-90, 0, 0]) { translate([0, 0, -shim_t]) cylinder(d = lock_d, h = 8); translate([0, 0, tab_t + 0.3]) cylinder(d = rl_nut_af/cos(30), h = 2.4, $fn = 6); }
  }
  %translate([-70, -5, -top_t]) difference() {
    cube([140, 35, top_t]);
    for (x = slots_b) translate([70 + x - hole_l/2, 5 - tab_clr, -1]) cube([hole_l, hole_w, top_t + 2]);
    translate([70 + mid_b - mid_w/2, 5 + mid_y[0], -1]) cube([mid_w, mid_y[1] - mid_y[0], top_t + 2]);   // the middle hole (MEASURE)
  }
}

// checks
board_low  = face_c[1] - (mic_w/2)*sin(45);          // the board's low edge above the Mirror's top
board_high = face_c[1] + (mic_w/2)*sin(45) + mic_t*cos(45);
echo(str("board edges ", board_low, " to ", board_high, " mm up (slid ", board_slide, " mm down the face); wedge x ", wx0, "..", wx1, " (", wx1 - wx0, ")"));
assert(board_low > 0.3, "the board's low edge hits the Mirror's top");
assert(mic_w <= face_l, "the board is wider than the face");
// the insert hole runs down and back at 45 degrees from the face; the solid block behind it leaves the base as
// the face it nears: the lowest point of its rim at the bottom must stay inside
skin = face_c[1] - screw_depth*cos(45) - (pilot_d/2)*cos(45);
echo(str("plastic under the insert holes: ", skin, " mm"));
assert(skin >= 0.35, "the insert holes break through the bottom");
assert(wx0 > -mic_l/2 + 2 && wx1 < mic_l/2 - 2, "the wedge sticks out past the board's ends");
assert(abs(pass_cx) + pass_wx/2 < mic_hx/2 - pad_d/2 - 2, "the cable passage runs into a screw pad");
assert(ribbon_slot || min([for (x = tab_x) abs(x - pass_cx) - tab_wx/2]) > pass_wx/2 + 1, "a tab runs into the cable passage");
// in the ribbon's slot, the tab and the ribbon share it: the gap in front of the tab takes the ribbon
rib_gap = hole_w - tab_clr - tab_t;
assert(!ribbon_slot || rib_gap >= 0.3, "no room for the ribbon in front of the tab");
assert(!ribbon_slot || (rl_z + lock_hole/2 < -top_t - 0.5 && rl_z - lock_hole/2 > -tab_len + 1.5), "the ribbon tab's lock bolt misses the tab below the steel");
assert(!ribbon_slot || rl_gap >= 1.5, "no room for the ribbon to turn over the lock nut");
assert(!ribbon_slot || -top_t - rl_z - lock_hole/2 >= 1.5, "the shim's hole comes too close to its top");
assert(!ribbon_slot || rl_z - shim_low > -tab_len, "the shim reaches below the tab");
assert(!ribbon_slot || shim_t + tab_t + 2.4 <= 8, "an M3 x 8 does not reach through the shim, tab and nut");
if (ribbon_slot) echo(str("ribbon tab lock: M3 x 8 through the shim, axis ", -rl_z, " mm under the top; ", rl_gap,
         " mm over the nut for the ribbon; ", rib_gap, " mm beside the tab in the slot; shim ", tab_wx + 2*(shim_clr + shim_lip), " x ", shim_t, " x ", -top_t - (rl_z - shim_low), " mm"));
// the notch for the USB-C plug must leave the near pad's insert hole walled in
notch_x = mid_b - mid_w/2 - 0.3;
// the notch over the middle hole must leave each insert hole walled in, and miss the ribbon's passage
assert(!ribbon_slot || min([for (s = [-1, 1]) abs(mid_b - s*mic_hx/2) - mid_w/2 - 0.3 - pilot_d/2]) > 0.3, "the USB-C notch cuts into an insert hole");
assert(!ribbon_slot || abs(mid_b - pass_cx) - mid_w/2 - 0.3 - pass_wx/2 > 1, "the USB-C notch runs into the ribbon's passage");
echo(str("tabs at x ", tab_x, ", spans ", tab_sp, (ribbon_slot ? str(" (sharing the slot with the ribbon, ", rib_gap, " mm in front for it)") : ""),
         "; passage x ", pass_cx - pass_wx/2, "..", pass_cx + pass_wx/2, "; middle hole x ", mid_b - mid_w/2, "..", mid_b + mid_w/2,
         (ribbon_slot ? str(", block notched from x ", notch_x) : "")));
assert(back_h < board_high - 0.5, "the block behind the face shows over the board's top edge");
assert(back_h > board_high - mic_w*sin(45) + 1, "the block is too low to back the face under the board");
assert(tab_t < fwd + leg - pocket_d*sqrt(2) - 1, "the tabs are deeper than the base");
// the hole's bottom corners must stay inside the rounded tip, with 1.5 mm to spare
assert(norm([lock_hole/2, lock_z - lock_hole/2 - (-tab_len + tab_wx/2)]) < tab_wx/2 - 1.5 || lock_z - lock_hole/2 > -tab_len + tab_wx/2,
       "the lock bolt hole runs into the tab's rounded tip");
assert(lock_z - lock_hole/2 > -tab_len + 2, "the lock bolt hole is too near the tab's tip");
assert(lock_z + lock_hole/2 < -top_t, "the lock hole reaches up into the slot");
if (len(lock_x) > 0) echo(str("lock bolt holes ", lock_hole, " mm, centers ", -lock_z, " mm under the Mirror's top; ",
         (lock_z - lock_hole/2) + tab_len, " mm of tab below them"));

show_mount = true;   // false lets another file include this one for its parts and checks only
part = "wedge";      // "shim": the shim instead, lying on its back for printing (openscad -D 'part="shim"' -o mic_shim.stl)
if (show_mount && part == "wedge") mount();
if (show_mount && part == "shim") translate([0, 0, 0]) rotate([90, 0, 0]) translate([-tab_x[0], shim_t, -rl_z]) shim();
if (show_ghosts) ghosts();
