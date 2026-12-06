// Internal mount for the Mirror hack: a tray for the reSpeaker XVF3800 core board.
//
// The tray lies on the panel. The board stands upright, centered under the top-left
// standoff, which a 14 mm sleeve shrouds completely; a bolt through the sleeve's top into
// the standoff pinches the whole tray to the panel. The tray's top edge presses against
// the inside of the top lip on both sides of it, which stops it rotating (use_bc sleeves
// the bottom standoff too). An arm
// along the lip carries a bracket for the panel-mount USB-C jack: the jack's flange sits
// straight against the lip with its port in the USB hole, and two M2.5 screws come from
// the bracket's back into the flange's bolt receivers. The bracket stops under the
// flange's top edge, leaving the strip above it in the USB hole open for the mic ribbon. use_hook adds a tab through another lip slot, once one is measured.
// Nothing covers the camera opening or the Wi-Fi window.
//
// Fitting: screw the jack to its bracket on the bench. Drop the sleeve over the standoff,
// check the top edge and the jack plate meet the lip, then bolt down.
// The sleeve is an open tube; put a washer on its rim.
//
// The underside is flat: print it face down, no supports.
//
// Coordinates, looking at the panel BACK with the top lip up:
//   x = right, y = up, y = 0 is the inside face of the top lip, x = 0 is the top-left standoff.
//   z = 0 is the panel surface; +z points away from the panel.
// "MEASURE" values are guesses until measured with calipers.

/* [Standoff triangle: measured] */
d_left  = 95;    // top-left to bottom standoff, center to center (ruler, +/-3)
d_right = 123;   // top-right to bottom standoff (ruler, +/-3)
d_top   = 185;   // top-left to top-right (ruler, least certain)
tl_down = 7.5;   // top-left standoff center below the lip (test prints: 8, 7, 8, then 7.5)
tr_down = 12;    // top-right standoff center below the lip

/* [Standoffs: MEASURE] */
so_h         = 9;    // height above the panel
so_bore      = 4.5;  // sleeve bore over the standoff (test prints: 6, 5, then 4.5)
sleeve_h     = 14;   // sleeve top above the panel; a washer on its rim takes the bolt head
sleeve_wall  = 1.75; // 8 mm outside with the 4.5 mm bore
bend_c       = 2;    // chamfer on the lip-side bottom edge, clear of the lip's bend radius

/* [Tray] */
tray_z  = 0;         // underside height above the panel (0: lies on it)
plate_t = 3;
bar_w   = 8;         // rails and ring around the board holes
top_w   = 8;         // the top rail, pressed against the lip
press   = 0.3;       // how far the top edge reaches past the lip face (interference)
use_bc  = true;      // a second sleeve on the bottom standoff, on an arm from the board's lower-right hole
bc_nudge = [0.16, -2.3]; // test-print correction to the ruler-triangle position (prints: 2 mm low of where it was)
use_brace = true;    // a bar from the USB bracket's right end down to the bottom sleeve, around the camera's right side
brace_elbow = [100, -48]; // where the brace turns, right of the camera opening
bc_slot = 0;         // 0: a round, tight bore like the top-left one; >0 slots it along the line from that
                     // standoff, if the ruler-measured position turns out to be off
bottom_press = false; // a bottom rail pressed on the enclosure bottom (needs enc_h to the 0.5 mm)

/* [USB hole in the top lip: measured; holds the USB-C jack and the mic ribbon] */
usb_x = [70, 82];    // starts 70 mm right of the top-left standoff, 12 wide (69 measured; test print: 1 mm right)
usb_z = [10, 19];    // 10 off the back wall, 9 deep
usb_shift = 3;       // the jack sits this far off the hole's center, away from the glass (4 asked; 3 is the most a 9 mm hole takes): the mic ribbon goes
                     // down the strip it leaves on the glass side, then through a slot in the bracket under the jack
usb_rib_w = 14;      // that slot, across: the 24-pin 0.5 mm FPC is ~13 wide; 11 was too narrow (had to be knifed out, 2026-11-23)
usb_shell_t = 2.4;   // the USB-C plug's metal shell, which has to pass the hole (the overmold stays on top)

/* [USB-C jack plate: photo estimates, MEASURE] */
use_usb       = true;
usb_flange    = [23, 7];   // flange width (x) and height (z) (photo)
usb_flange_t  = 6.6;       // flange depth, front to back (measured)
usb_body      = [13, 8];   // plug backing behind the flange: width (x) and height (z) (measured)
usb_pitch     = 16.25;     // bolt receiver centers in the flange (measured)
usb_screw_d   = 4.5;       // M4 clearance (measured: M4)
usb_bracket_t = 3;         // bracket behind the flange
usb_margin    = 2;         // bracket past the flange's ends
usb_margin_r  = 0.5;       // on the right (+x) end only 0.5, clear of the mic wedge's tab in the slot above it
usb_clr       = 0.3;
usb_top_gap   = 0.5;       // bracket top below the flange's top edge, leaving the hole's top strip for the ribbon

/* [Camera at the camera opening: Arducam UC-D53 USB camera board (measured: holes 28 mm square, 8 mm lens front to board back)] */
use_cam   = true;
cam_tip   = 0.5;     // lens front above the panel's back face: it looks out through the camera opening
cam_rot   = 180;     // 180: the USB connector's plug points right, into the open space by the brace (rotate the image in software); 270 points it up, for a portrait picture
cam_tilt  = 15;      // degrees the camera looks down, pivoting on its lens: 5 undoes the Mirror leaning back 5, and 10 more because it sits near the top and was already aimed high (2026-11-23 photo). 0 = flat, on nuts
cam_lens_std = [4, 5, 6, 8, 10, 12, 14, 16, 20];   // tilted: screw lengths to pick from; each post gets the longest whose tip stays cam_tip_clr off the panel
cam_tip_clr = 0.5;
cam_board_t = 1.6;   // PCB thickness (MEASURE; it sets how tall the lens stands off the board's front)
cam_lens  = 10.8;    // the camera module's can across, about 9 (photo), with room for it sitting a little off center
cam_lens_h = 8 - cam_board_t;   // lens front above the board's front: 8 mm from the lens front to the board's back (measured)
cam_holes = [[-14, -14], [14, -14], [-14, 14], [14, 14]];  // mounting holes, 28 mm square, centered on the lens (measured)
cam_board = [[-15.5, -15.5], [15.5, 15.5]];   // board outline, from the lens axis (31 mm square, from a photo: MEASURE)
cam_back  = 4.5;     // tallest part on the board's back: the side-entry 4-pin USB connector (JST-GH-style, about 4.25)
cam_depth = cam_board_t + cam_back;  // board front to the back of its tallest part
cam_conn  = [[-15.5, -12], [-11, -4.5]];  // the 4-pin USB connector on the board's back, at cam_rot = 0 (from two photos)
cam_conn_dir = [-1, 0];  // which way its plug goes in, at cam_rot = 0
cam_plug  = 12;      // the plug and its wires' first bend, past the connector's mouth
cam_bolt  = 2.5;     // M2.5: the board's holes pass one (tested 2026-12-02); 2 for M2
// screw x 8 from the board's back, down the post, into a nut trapped underneath
cam_screw  = cam_bolt == 2.5 ? 2.8 : 2.4;   // clearance
cam_nut_af = cam_bolt == 2.5 ? 5.4 : 4.3;   // nut across flats (5.0 / 4.0) plus clearance
cam_nut_t  = cam_bolt == 2.5 ? 2.0 : 1.6;   // nut thickness
cam_nut_h  = cam_nut_t + 1;  // trap depth: the nut sits at its top, so a x 8 screw runs through it and stops 0.5 off the panel
cam_post_d = cam_bolt == 2.5 ? 9 : 7;      // the posts the board's corners rest on; nothing else touches its front
cam_ring_w = 5;      // the tray-level square joining the posts' feet, round the lens
cam_arm_w = 6;       // bars from that square out to the tray

/* [Optional hook through a lip slot] */
use_hook = false;
slot_x   = [20, 38]; // slot ends, x (the wide slot right of the standoff: MEASURE before use)
slot_z   = [10, 15]; // slot's near and far edges above the panel (MEASURE)
hook_len = 2.5;      // how far the tab pokes through the slot
hook_clr = 0.4;      // clearance each side in the slot

/* [Panel openings: estimated from photos, MEASURE] */
cam_c   = [69, -39]; // round camera opening, center
cam_r   = 19;        // and radius
wifi_lo = [119, -45]; // square Wi-Fi window, lower-left corner
wifi_hi = [174, -2];  // and upper-right corner
open_clr = 2;        // minimum gap between any part and an opening

/* [reSpeaker XVF3800 core board] */
core_rot    = 0;       // 0 = long side horizontal (USB-C edge down), 90 = long side vertical
core_dx     = 11;      // hole pattern center, x: right of the sleeve so the MIC ribbon (connector about -8..+9 from center) rises clear of it
core_top_gap = 0.5;    // board's top edge below the sleeve; the board sits as high as that allows
core_hx = 62.5; core_hy = 44.2; // M3 hole spacing, long x short (Seeed's STEP model; 62 x 44 by ruler)
core_margin = [4, 4];  // board edge past the hole centers, [short side, long side]: 70.5 x 52.2 board (Seeed's STEP)
core_boss_h = 6;       // board underside at tray_z + plate_t + core_boss_h, clear of the lip tab
core_boss_lift = 2;    // the two bottom (southern) bosses this much taller, all four tops cut to the board's slope: room under the board for the incoming USB-C plug; M3 x 12 bolts there land like the x 10s on top
core_hole_d = 3.4;     // M3 clearance: nylon bolts down through board and boss
core_nut_af = 5.8;     // M3 nut across flats (5.5) plus clearance, trapped in the tray's underside
core_nut_h  = 2.6;     // M3 nut (2.4) plus clearance

/* [Black tab on the bottom lip, under the board: estimated from photos, MEASURE] */
tab_lo = [-29, -80];
tab_hi = [-15, -70];
tab_h  = 0;            // height off the panel; 0 = ignore it. If it is real, set it and the render stops on a clash

/* [Enclosure and printer] */
enc_h = 82;            // lip face to enclosure bottom, inside (test print: 84 was 1-2 mm too tall)
bed   = 256;           // Bambu P1S

/* [Preview] */
show_ghosts = true;

$fn = 48;

// ---- standoff positions -------------------------------------------------
assert(d_left + d_right > d_top && d_left + d_top > d_right && d_right + d_top > d_left,
       "standoff distances cannot form a triangle");
tl = [0, -tl_down];
tr_dx = sqrt(d_top*d_top - (tr_down - tl_down)*(tr_down - tl_down));
tr = [tr_dx, -tr_down];
th = atan2(tl_down - tr_down, tr_dx);              // tilt of the top edge
lbx = (d_top*d_top + d_left*d_left - d_right*d_right) / (2*d_top);
lby = -sqrt(d_left*d_left - lbx*lbx);
bc = [tl.x + lbx*cos(th) - lby*sin(th), tl.y + lbx*sin(th) + lby*cos(th)] + bc_nudge;
so = use_bc ? [tl, bc] : [tl];

z0 = tray_z;
z1 = tray_z + plate_t;
sleeve_od = so_bore + 2*sleeve_wall;
slide = use_hook ? hook_len + 0.5 : 2; // fitting travel, and the length of the screw slots

// ---- core board ------------------------------------------------------------
hx = core_rot == 90 ? core_hy : core_hx;
hy = core_rot == 90 ? core_hx : core_hy;
mg = core_rot == 90 ? core_margin : [core_margin[1], core_margin[0]];
core = [core_dx, tl.y - sleeve_od/2 - core_top_gap - hy/2 - mg.y];   // as high as the sleeve allows, leaving room below for the USB plug
// [0] lower-left, [1] upper-left, [2] lower-right, [3] upper-right
holes = [for (sx = [-1, 1], sy = [-1, 1]) core + [sx*hx/2, sy*hy/2]];
board_lo = core - [hx/2 + mg.x, hy/2 + mg.y];
board_hi = core + [hx/2 + mg.x, hy/2 + mg.y];
// the board tips up at the bottom by core_boss_lift: its underside is a plane through the top
// holes at z1 + core_boss_h, and every boss top is cut to that plane so the board sits flat on all four
board_tilt = atan(core_boss_lift / hy);
board_top_y = core.y + hy/2;
module under_board() {
  translate([0, board_top_y, z1 + core_boss_h]) rotate([-board_tilt, 0, 0]) translate([-500, -500, -100]) cube([1000, 1000, 100]);
}

// ---- tray outline: rectangles [lo, hi] and bars [from, to] -------------------
tray_l = holes[0].x - bar_w/2;
tray_r = holes[2].x + bar_w/2;
// USB plate: centered on the USB hole, flange behind it
uc   = [(usb_x[0] + usb_x[1])/2, (usb_z[0] + usb_z[1])/2 + usb_shift];   // port center: x, and z above the panel
ucx0 = uc.x - usb_flange.x/2 - usb_margin;
ucx1 = uc.x + usb_flange.x/2 + usb_margin_r;
uyf  = press - usb_flange_t;                    // bracket front: holds the flange's front face against the lip
uyk  = uyf - usb_bracket_t;                     // bracket back
uzt  = uc.y + usb_flange.y/2 - usb_top_gap;      // bracket top
brace_start = [ucx1 - bar_w/2, min(uyk, -top_w) + bar_w/2];   // the USB floor's lower-right corner
rail_r = max(tray_r, use_hook ? slot_x[1] - hook_clr : tray_r, use_usb ? ucx1 : tray_r);
rects = concat(
  [[[tray_l, -top_w], [rail_r, press]]],                    // top rail, out to the jack plate
  [[[tray_l, min(-top_w, holes[1].y)], [tray_r, press]]],   // across the board it swallows the ring's top bar, no sliver between
  bottom_press ? [[[tray_l, -enc_h - press], [tray_r, -enc_h + top_w]]] : [],
  use_usb ? [[[ucx0, min(uyk, -top_w)], [ucx1, press]]] : []
);
bars = concat(
  [for (i = [[0, 1], [1, 3], [3, 2], [2, 0]]) [holes[i[0]], holes[i[1]]]],   // ring around the holes
  [[holes[1], [holes[1].x, -top_w/2]], [holes[3], [holes[3].x, -top_w/2]]],  // up to the top rail
  bottom_press ? [[holes[0], [holes[0].x, -enc_h]], [holes[2], [holes[2].x, -enc_h]]] : [],
  use_bc ? [[holes[2], bc]] : [],
  use_usb && use_bc && use_brace ? [[brace_start, brace_elbow], [brace_elbow, bc]] : []
);
// ---- camera ------------------------------------------------------------------
function crot(p) = [p.x*cos(cam_rot) - p.y*sin(cam_rot), p.x*sin(cam_rot) + p.y*cos(cam_rot)];
function cam_pt(p) = cam_c + crot(p);
function at_y(a, b, y) = a + (b - a)*((y - a.y)/(b.y - a.y));
function at_x(a, b, x) = a + (b - a)*((x - a.x)/(b.x - a.x));
// Tilt: the camera turns about the panel's x axis through its lens tip, its top edge coming toward
// the panel, so it looks cam_tilt degrees down. The tip rises so the lens's top edge keeps cam_tip.
ct = use_cam ? cam_tilt : 0;
cam_tip_e = cam_tip + cam_lens/2*sin(ct);
// a point on the camera: q is its offset across the board (after cam_rot), w its height along the lens axis
// from the lens tip; with ct = 0 this is plain [cam_c + q, cam_tip + w]
function cam_w(q, w) = [cam_c.x + q.x, cam_c.y + q.y*cos(ct) + w*sin(ct), cam_tip_e - q.y*sin(ct) + w*cos(ct)];
function cam_corners(lo, hi) = [[lo.x, lo.y], [hi.x, lo.y], [lo.x, hi.y], [hi.x, hi.y]];
function cam_span(lo, hi, w0, w1) = [for (c = cam_corners(lo, hi)) for (w = [w0, w1]) cam_w(crot(c), w)];
function lo3(ps) = [min([for (p = ps) p.x]), min([for (p = ps) p.y]), min([for (p = ps) p.z])];
function hi3(ps) = [max([for (p = ps) p.x]), max([for (p = ps) p.y]), max([for (p = ps) p.z])];
cam_front = cam_tip + cam_lens_h;   // the camera board's front, along the lens axis from the panel (the height when flat)
cam_top   = cam_front + cam_depth;  // the back of the camera's USB-C jack, above the panel (when flat)
// where each post meets the board's front, and where its axis (along the lens axis) reaches the tray
function cam_post_top(h) = cam_w(crot(h), cam_lens_h);
function cam_post_foot(h) = let(t = cam_post_top(h)) [t.x, t.y - (t.z - z0)*tan(ct)];
// the tilted posts' screws: the longest standard length whose tip (its low edge) stays cam_tip_clr off the panel
function cam_tip_z(h, L) = cam_post_top(h).z - (L - cam_board_t)*cos(ct) - cam_screw/2*sin(ct);
function cam_len(h) = max(concat([0], [for (L = cam_lens_std) if (L - cam_board_t > cam_nut_t && cam_tip_z(h, L) >= z0 + cam_tip_clr) L]));
// the nut pocket's top, along the post from its top: the screw's tip comes 0.1 through the nut
function cam_nut_top(h) = cam_len(h) - cam_board_t - cam_nut_t - 0.1;
// height off the panel of the camera's plane at height w along the lens axis, where it crosses panel y
// (tilted, it falls toward the top: its highest point over a strip is at the strip's lowest y)
function cam_z_at(y, w) = let(v = (y - cam_c.y - w*sin(ct))/cos(ct)) cam_tip_e - v*sin(ct) + w*cos(ct);
// arms from the pedestal to the tray: the ring's right bar, the brace, the bar to the bottom sleeve
cam_feet = use_cam ? concat(
  [[holes[2].x, cam_c.y]],
  use_usb && use_bc && use_brace ? [brace_elbow.y < cam_c.y ? at_y(brace_start, brace_elbow, cam_c.y) : at_y(brace_elbow, bc, cam_c.y)] : [],
  use_bc ? [at_x(holes[2], bc, cam_c.x)] : []) : [];
cam_ring_r = max([for (h = cam_holes) abs(h.x)]);   // the posts' square, half across
cam_bars = use_cam ? concat(
  [for (i = [[0, 1], [1, 3], [3, 2], [2, 0]]) [cam_post_foot(cam_holes[i[0]]), cam_post_foot(cam_holes[i[1]])]],   // the square under the posts' feet
  [for (f = cam_feet) [cam_c + (f - cam_c)/norm(f - cam_c)*cam_ring_r, f]]) : [];                   // arms from its sides to the tray
pad_r = sleeve_od/2;

// ---- checks ------------------------------------------------------------------
function rect_dist(lo, hi, p) = norm([max(lo.x - p.x, 0, p.x - hi.x), max(lo.y - p.y, 0, p.y - hi.y)]);
function seg_dist(a, b, p) = let(ab = b - a, t = max(0, min(1, ((p - a)*ab)/(ab*ab)))) norm(a + t*ab - p);
function seg_rect_dist(a, b, lo, hi) = min([for (i = [0:100]) rect_dist(lo, hi, a + (b - a)*i/100)]);
function rects_gap(alo, ahi, blo, bhi) = norm([max(blo.x - ahi.x, 0, alo.x - bhi.x), max(blo.y - ahi.y, 0, alo.y - bhi.y)]);
function circ_rect_gap(c, r, lo, hi) = rect_dist(lo, hi, c) - r;

cam_gap = min(concat(
  [for (s = bars) seg_dist(s[0], s[1], cam_c) - bar_w/2],
  [for (r = rects) rect_dist(r[0], r[1], cam_c)],
  [for (p = so) norm(p - cam_c) - pad_r],
  [rect_dist(board_lo, board_hi, cam_c)])) - cam_r;
wifi_gap = min(concat(
  [for (s = bars) seg_rect_dist(s[0], s[1], wifi_lo, wifi_hi) - bar_w/2],
  [for (s = cam_bars) seg_rect_dist(s[0], s[1], wifi_lo, wifi_hi) - cam_arm_w/2],
  [for (r = rects) rects_gap(r[0], r[1], wifi_lo, wifi_hi)],
  [for (p = so) circ_rect_gap(p, pad_r, wifi_lo, wifi_hi)],
  [rects_gap(board_lo, board_hi, wifi_lo, wifi_hi)]));
// the black tab only matters where it is taller than the part above it
tab_gap = min(concat(
  tab_h > z0 ? [for (s = bars) seg_rect_dist(s[0], s[1], tab_lo, tab_hi) - bar_w/2] : [],
  tab_h > z0 ? [for (r = rects) rects_gap(r[0], r[1], tab_lo, tab_hi)] : [],
  tab_h > z0 ? [for (p = so) circ_rect_gap(p, pad_r, tab_lo, tab_hi)] : [],
  tab_h > z1 ? [for (h = holes) circ_rect_gap(h, 3.25, tab_lo, tab_hi)] : [],
  tab_h > z1 + core_boss_h ? [rects_gap(board_lo, board_hi, tab_lo, tab_hi)] : [],
  [99]));
// the screw head must stay reachable past the board's top edge
head_gap = (tl.y - pad_r) - board_hi.y;   // board clear of the sleeve and its bolt

lowest   = min(concat([for (s = bars) min(s[0].y, s[1].y) - bar_w/2], [for (r = rects) r[0].y],
                      [for (p = so) p.y - pad_r], [board_lo.y]));
leftmost = min(board_lo.x, tray_l);
rightmost = max(concat([for (r = rects) r[1].x], [for (p = so) p.x + pad_r], [board_hi.x]));
highest  = press + (use_hook ? hook_len : 0);

echo(str("bottom standoff at x=", bc.x, " y=", bc.y, "  top-edge tilt ", th, " deg"));
echo(str("board spans x ", board_lo.x, "..", board_hi.x, ", y ", board_lo.y, "..", board_hi.y));
ribbon_x = [core.x - 6, core.x + 7.1];   // the 13 mm FPC as it leaves the MIC connector (photo estimate)
echo(str("MIC ribbon x ", ribbon_x, ", sleeve edge ", tl.x + pad_r));
assert(ribbon_x[0] > tl.x + pad_r + 0.5, "the sleeve sits over the MIC ribbon");
echo(str("gaps: camera ", cam_gap, ", Wi-Fi ", wifi_gap, ", sleeve to board edge ", head_gap));
echo(str("lowest point ", lowest, " (enclosure bottom ", -enc_h, "); footprint ",
         rightmost - leftmost, " x ", highest - lowest, " mm (bed ", bed, ")"));
assert(bottom_press || lowest > -enc_h, "the tray reaches below the enclosure");
assert(cam_gap >= open_clr, "the tray covers or crowds the camera opening");
assert(wifi_gap >= open_clr, "the tray covers or crowds the Wi-Fi window");
assert(tab_gap > 0, "the tray hits the black tab on the bottom lip");
assert(sleeve_h > so_h, "the sleeve does not cover the standoff");
assert(sleeve_h >= z1, "the sleeve is lower than the tray");
assert(head_gap > 0, "the board covers the top-left sleeve");
assert(core_nut_af/cos(30) < bar_w, "the board nut traps are wider than the ring bars");
assert(core_nut_h < plate_t, "the board nut traps go through the tray");
assert(!use_hook || slot_z[1] - hook_clr > z0 + 1, "the lip slot is lower than the tray: the tab cannot reach it");
// the USB jack's body drops through the USB hole: keep the tray out from under it
assert(!use_hook || slot_x[1] < usb_x[0] || slot_x[0] > usb_x[1], "the hook would fill the USB hole");
assert(!use_usb || !use_hook || slot_x[1] < ucx0 || slot_x[0] > ucx1, "the hook runs into the USB clamp");
assert(!use_usb || uc.y - usb_body.y/2 - usb_clr > z1 + 1, "the jack body sits too low over the floor");
// the ribbon's strip in the USB hole, between the hole's glass-side edge and the jack's flange
rib_strip = (uc.y - usb_flange.y/2) - usb_z[0];
// the plug's metal shell has to pass the hole: its wall-side face against the hole's wall-side edge
shell_clr = usb_z[1] - (uc.y + usb_shell_t/2);
echo(str("USB jack ", usb_shift, " mm off center: port at ", uc.y, " mm off the panel; ribbon strip in the hole ", rib_strip,
         " mm; plug shell to the hole's far edge ", shell_clr, " mm", shell_clr < 0.3 ? "  <-- TOO TIGHT: the plug hits the hole's edge" : ""));
assert(!use_usb || usb_shift <= 0 || rib_strip >= 1.5, "no room for the ribbon beside the USB jack");
assert(!use_usb || ucx1 - (uc.x + usb_pitch/2 + usb_screw_d/2) >= 1.2, "the bracket's right end is too thin round its screw hole");
// the ribbon slot under the jack: inside the bracket's ends, and below the jack's screw holes
rib_slot_top = uc.y - usb_body.y/2 - usb_clr;
echo(str("ribbon slot ", usb_rib_w, " wide, ", usb_z[0] + 0.3, "..", rib_slot_top, " mm off the panel; walls ",
         (uc.x - usb_rib_w/2) - ucx0, " / ", ucx1 - (uc.x + usb_rib_w/2), " mm; screw holes from ", uc.y - usb_screw_d/2, " mm"));
assert(!use_usb || usb_shift <= 0 || min((uc.x - usb_rib_w/2) - ucx0, ucx1 - (uc.x + usb_rib_w/2)) >= 2, "the ribbon slot leaves the bracket's ends too thin");
assert(!use_usb || usb_shift <= 0 || rib_slot_top < uc.y - usb_screw_d/2 - 1, "the ribbon slot runs into the jack's screw holes");
assert(rightmost - leftmost <= bed - 6 && highest - lowest <= bed - 6, "the tray does not fit the print bed");
if (use_cam) {
  echo(str("camera: lens at ", cam_c, ", looking ", ct, " deg down; tip ", cam_tip_e, " mm off the panel; board front ", cam_front,
           " along the lens axis; feet ", cam_feet));
  assert(len(cam_feet) >= 2, "the camera pedestal needs at least two arms to the tray");
  assert(ct >= 0 && ct <= 25, "cam_tilt is 0 to 25 degrees down");
  // nothing may come near the lens: the square under the posts stays well outside it
  assert(cam_ring_r - max(cam_ring_w, cam_post_d)/2 > cam_lens/2 + 2, "the camera's posts or square crowd the lens");
  if (ct == 0) {
    assert(cam_post_d - cam_nut_af/cos(30) >= 2, "the camera posts are too thin round their nut traps");
    // a x 8 screw from the board's back: through the board and the post, its tip 0.5 above the panel, through the whole nut
    cam_tipz = cam_front + cam_board_t - 8;
    echo(str("camera screws: M", cam_bolt, " x 8, tip at ", cam_tipz, " mm; nut from ", cam_nut_h - cam_nut_t, " to ", cam_nut_h, " mm"));
    assert(cam_tipz > 0.2 && cam_tipz < cam_nut_h - cam_nut_t, "a x 8 screw does not run through the trapped nut without reaching the panel");
  } else {
    // tilted: each post's screw from the board's back, down the post, through a nut in a hex pocket open underneath
    tops = [for (h = cam_holes) cam_post_top(h)];
    lens = [for (h = cam_holes) cam_len(h)];
    echo(str("camera posts: tops ", [for (t = tops) t.z], " mm off the panel; M", cam_bolt, " x ", lens,
             "; nut pocket tops ", [for (h = cam_holes) cam_nut_top(h)], " mm down each post (plastic above the nut)"));
    for (i = [0 : len(cam_holes) - 1]) assert(lens[i] > 0, "no screw length fits a camera post");
    assert(min([for (h = cam_holes) cam_nut_top(h)]) >= 1, "less than 1 mm of plastic over a camera nut");
    assert(cam_post_d - cam_nut_af/cos(30) >= 2, "the camera posts are too thin round their nut pockets");
    assert(min([for (t = tops) t.z]) - z0 > cam_post_d/2*sin(ct) + 1, "a camera post is too short to lean");
  }
  // the camera board, as tilted, must miss the USB jack hanging behind the lip bracket and the sound board
  cbp = cam_span(cam_board[0], cam_board[1], cam_lens_h, cam_lens_h + cam_board_t);
  cb3l = lo3(cbp); cb3h = hi3(cbp);
  cbl = [cb3l.x, cb3l.y]; cbh = [cb3h.x, cb3h.y];
  echo(str("camera board spans x ", cbl.x, "..", cbh.x, ", y ", cbl.y, "..", cbh.y, ", ", cb3l.z, "..", cb3h.z, " mm up; USB jack body bottom ", uc.y - usb_body.y/2, " mm up"));
  assert(!use_usb || rects_gap(cbl, cbh, [uc.x - usb_body.x/2, uyk - 15], [uc.x + usb_body.x/2, uyk]) > 1
         || cam_z_at(max(cbl.y, uyk - 15), cam_lens_h + cam_board_t) < uc.y - usb_body.y/2 - 0.5, "the camera board runs into the USB jack's body");
  assert(cbl.x > board_hi.x + 1 || cb3l.z + 1 < z1 + core_boss_h, "the camera stack hits the sound board");
  // the USB plug and its wires, out of the connector's mouth, at the height of the board's back
  mouth = cam_conn_dir.x < 0 ? [[cam_conn[0].x - cam_plug, cam_conn[0].y], [cam_conn[0].x, cam_conn[1].y]]
        : cam_conn_dir.x > 0 ? [[cam_conn[1].x, cam_conn[0].y], [cam_conn[1].x + cam_plug, cam_conn[1].y]]
        : cam_conn_dir.y < 0 ? [[cam_conn[0].x, cam_conn[0].y - cam_plug], [cam_conn[1].x, cam_conn[0].y]]
        :                      [[cam_conn[0].x, cam_conn[1].y], [cam_conn[1].x, cam_conn[1].y + cam_plug]];
  pp = cam_span(mouth[0], mouth[1], cam_lens_h + cam_board_t, cam_lens_h + cam_board_t + cam_back);
  p3l = lo3(pp); p3h = hi3(pp);
  plo = [p3l.x, p3l.y]; phi = [p3h.x, p3h.y]; pz = [p3l.z, p3h.z];
  echo(str("camera USB plug runs x ", plo.x, "..", phi.x, ", y ", plo.y, "..", phi.y, ", ", pz[0], "..", pz[1], " mm up"));
  assert(rects_gap(plo, phi, board_lo, board_hi) > 1 || pz[0] > z1 + core_boss_h + 1.6, "the camera's USB plug runs into the sound board");
  assert(!use_bc || rects_gap(plo, phi, bc - [pad_r, pad_r], bc + [pad_r, pad_r]) > 1 || pz[0] > sleeve_h, "the camera's USB plug runs into the bottom sleeve");
  assert(!use_usb || rects_gap(plo, phi, [uc.x - usb_body.x/2, uyk - 15], [uc.x + usb_body.x/2, uyk]) > 1
         || pz[1] < uc.y - usb_body.y/2, "the camera's USB plug runs into the lip's USB jack");
}

// ---- parts ---------------------------------------------------------------
module bar(a, b, w = bar_w) hull() { translate(a) circle(d = w); translate(b) circle(d = w); }

module tray2d() {
  for (r = rects) translate(r[0]) square(r[1] - r[0]);
  for (s = bars) bar(s[0], s[1]);
  for (p = so) slot2d(p, sleeve_od);
  for (s = cam_bars) bar(s[0], s[1], cam_arm_w);
}

// The camera mount: four posts at the board's corner holes, on a tray-level square round the
// lens, with arms out to the tray. Only the posts touch the board; screws from its back
// run down the posts into nuts trapped underneath.
// Tilted (cam_tilt > 0), the posts lean along the lens axis so their tops sit square under the
// board, and each takes a nut in a hex pocket open underneath, like the flat ones; the feet are trimmed flat at the tray.
// The short and tall posts get different screw lengths (cam_len), and each pocket's top sits where its screw just runs through the nut.
module cam_post_axis(h) translate(cam_post_top(h)) rotate([-ct, 0, 0]) children();
module cam_posts() for (h = cam_holes)
  if (ct == 0) translate(concat(cam_pt(h), [z0])) cylinder(d = cam_post_d, h = cam_front - z0);
  else let(pl = (cam_post_top(h).z - z0)/cos(ct) + cam_post_d*tan(ct) + 1) difference() {
    cam_post_axis(h) translate([0, 0, -pl]) cylinder(d = cam_post_d, h = pl);
    translate(concat(cam_post_foot(h) - [cam_post_d*2, cam_post_d*2], [z0 - 20])) cube([cam_post_d*4, cam_post_d*4, 20]);
  }
module cam_cuts() for (h = cam_holes)
  if (ct == 0) translate(concat(cam_pt(h), [z0 - 1])) {
    cylinder(d = cam_screw, h = cam_front + 2);
    cylinder(d = cam_nut_af/cos(30), h = cam_nut_h + 1, $fn = 6);   // nut trap, open underneath: the panel keeps the nut in
  }
  else cam_post_axis(h) {
    translate([0, 0, -30]) cylinder(d = cam_screw, h = 31, $fn = 24);
    // nut pocket, open underneath: the nut lies on the panel until the screw pulls it up to the pocket's top
    translate([0, 0, -30]) cylinder(d = cam_nut_af/cos(30), h = 30 - cam_nut_top(h), $fn = 6);
  }

// Sleeve over a standoff: an open tube from the panel to sleeve_h. The bolt goes straight
// down it into the standoff; a washer on the rim takes the head.
// The top-left sleeve is round; the bottom one is slotted along the line from it.
function slot_len(p) = p == tl ? 0 : bc_slot;
function slot_dir(p) = p == tl ? [1, 0] : let(v = p - tl) v / norm(v);
module slot2d(p, d) hull() for (k = [-1, 1]) translate(p + k*slot_len(p)/2*slot_dir(p)) circle(d = d);

module sleeve(p) linear_extrude(sleeve_h) slot2d(p, sleeve_od);

module sleeve_cut(p) translate([0, 0, -1]) linear_extrude(sleeve_h + 2) slot2d(p, so_bore);

module hook() {
  x0 = slot_x[0] + hook_clr;
  w  = slot_x[1] - slot_x[0] - 2*hook_clr;
  zt0 = max(z0, slot_z[0] + hook_clr);
  zt1 = slot_z[1] - hook_clr;
  // riser up from the rail to the slot's height, flush with the lip face
  if (zt1 > z1) translate([x0, -top_w, z1 - 0.01]) cube([w, top_w + press, zt1 - z1 + 0.01]);
  // the tab through the slot
  translate([x0, press - 0.01, zt0]) cube([w, hook_len + 0.01, zt1 - zt0]);
}

// The jack's flange sits straight against the lip, its port in the USB hole. This bracket
// sits behind the flange; M2.5 screws go in from its back, through it, into the flange's
// bolt receivers. The U-slot, open at the top, takes the plug backing.
module usb_clamp() {
  translate([ucx0, uyk, z0]) cube([ucx1 - ucx0, usb_bracket_t, uzt - z0]);
}

module usb_cuts() {
  // U-slot for the plug backing, open at the top
  translate([uc.x - usb_body.x/2 - usb_clr, uyk - 1, uc.y - usb_body.y/2 - usb_clr])
    cube([usb_body.x + 2*usb_clr, usb_bracket_t + 2, 50]);
  for (s = [-1, 1]) translate([uc.x + s*usb_pitch/2, uyk - 1, uc.y]) rotate([-90, 0, 0])
    cylinder(d = usb_screw_d, h = usb_bracket_t + 2);
  // the mic ribbon's slot under the jack: from the hole's glass-side edge up into the U-slot
  if (usb_shift > 0) translate([uc.x - usb_rib_w/2, uyk - 1, usb_z[0] + 0.3])
    cube([usb_rib_w, usb_bracket_t + 2, uc.y - usb_body.y/2 - usb_clr - usb_z[0]]);
}

module mount() {
  difference() {
    union() {
      translate([0, 0, z0]) linear_extrude(plate_t) tray2d();
      for (h = holes) intersection() {
        translate([h.x, h.y, z1 - 0.01]) cylinder(d = 6.5, h = core_boss_h + core_boss_lift + 2);
        under_board();
      }
      for (p = so) sleeve(p);
      if (use_hook) hook();
      if (use_usb) usb_clamp();
      if (use_cam) cam_posts();
    }
    for (p = so) sleeve_cut(p);
    // clear the lip's bend: chamfer the lip-side bottom edge
    translate([-200, press, 0]) rotate([45, 0, 0]) cube([500, bend_c*sqrt(2), bend_c*sqrt(2)], center = true);
    if (use_usb) usb_cuts();
    if (use_cam) cam_cuts();
    for (h = holes) translate([h.x, h.y, z0 - 1]) {
      cylinder(d = core_hole_d, h = plate_t + core_boss_h + core_boss_lift + 2);
      cylinder(d = core_nut_af/cos(30), h = core_nut_h + 1, $fn = 6);   // nut trap, open underneath
    }
  }
}

module ghosts() {
  if (use_cam) translate([cam_c.x, cam_c.y, cam_tip_e]) rotate([-ct, 0, 0]) translate([0, 0, -cam_tip]) rotate([0, 0, cam_rot]) {
    %translate([-cam_lens/2, -cam_lens/2, cam_tip]) cube([cam_lens, cam_lens, cam_lens_h]);
    %translate([cam_board[0].x, cam_board[0].y, cam_front]) cube([cam_board[1].x - cam_board[0].x, cam_board[1].y - cam_board[0].y, cam_board_t]);
    %translate([cam_conn[0].x, cam_conn[0].y, cam_front + cam_board_t]) cube([cam_conn[1].x - cam_conn[0].x, cam_conn[1].y - cam_conn[0].y, cam_back]);
    %translate([cam_conn[0].x - cam_plug, cam_conn[0].y + 1, cam_front + cam_board_t + 0.5]) cube([cam_plug, cam_conn[1].y - cam_conn[0].y - 2, cam_back - 1]);
  }

  %for (p = [tl, tr, bc]) translate([p.x, p.y, 0]) cylinder(d = 3.3, h = so_h);
  %translate([0, board_top_y, z1 + core_boss_h]) rotate([-board_tilt, 0, 0]) translate([board_lo.x, board_lo.y - board_top_y, 0]) cube([board_hi.x - board_lo.x, board_hi.y - board_lo.y, 1.6]);
  %translate([cam_c.x, cam_c.y, -0.5]) cylinder(r = cam_r, h = 0.5);
  %translate([wifi_lo.x, wifi_lo.y, -0.5]) cube([wifi_hi.x - wifi_lo.x, wifi_hi.y - wifi_lo.y, 0.5]);
  %translate([tab_lo.x, tab_lo.y, 0]) cube([tab_hi.x - tab_lo.x, tab_hi.y - tab_lo.y, tab_h]);
  if (use_usb) %translate([uc.x - usb_flange.x/2, uyf, uc.y - usb_flange.y/2]) cube([usb_flange.x, usb_flange_t, usb_flange.y]);
  if (use_usb) %translate([uc.x - usb_body.x/2, uyk - 15, uc.y - usb_body.y/2]) cube([usb_body.x, 15, usb_body.y]);
  // the lip, with its slot
  %translate([-60, 0, 0]) difference() {
    cube([260, 1, 20]);
    translate([usb_x[0] + 60, -1, usb_z[0]]) cube([usb_x[1] - usb_x[0], 3, usb_z[1] - usb_z[0]]);
    if (use_hook) translate([slot_x[0] + 60, -1, slot_z[0]]) cube([slot_x[1] - slot_x[0], 3, slot_z[1] - slot_z[0]]);
  }
}

show_mount = true;   // false lets another file include this one for its parts and checks only
if (show_mount) mount();
if (show_ghosts) ghosts();
