// Arm mount: hangs a board off a mounting hole in the Mirror's frame.
//
// An arm runs `reach` mm from the mounting hole on the upper level, a riser drops `drop` mm
// to the lower level, and an open frame of bars carries the board on four standoffs. A flat
// web and a rib tie the riser to the frame. Nylon screws go down through the standoffs into
// nuts trapped in hex pockets underneath, so the frame still lies flat.
//
// Coordinates: the mounting hole at the origin on the upper level; the lower level is
// z = 0, the upper level z = drop. +x runs along the arm toward the board. side = -1 puts
// the board on the -y side (the Pi 5 mount), +1 on the +y side (the amp mount).
//
// Ported from the Pi 5 mount v3 generator (manifold3d, axon session "Flat arm STL with M3
// holes"); pi_mount.scad reproduces that part.
//
// Print with the lower level on the bed; the arm needs supports under it.

module arm_mount(
  // board
  hx, hy,                 // hole spacing along the arm, and across it
  inset,                  // hole centers in from the board's edges
  so_h, so_d,             // standoff height and diameter
  clear,                  // screw clearance hole
  nut_af, nut_depth,      // nut pocket from below: across flats, depth
  boss_d,                 // wider base around each standoff
  link_x1 = undef,        // where the web and rib end (default: 65% across the holes)
  center = undef,         // [along the arm, off its centerline] of the hole pattern; default: gap/shift/margin layout
  side = -1,
  // arm (as on the Pi 5 mount)
  drop = 15, reach = 90, arm_t = 3, arm_w = 10, hole_d = 3.4, wall = 3,
  // frame
  plate_t = 2, bar = 8, gap = 12, shift = 15, margin = 3, rib_w = 4, rib_h = 7,
  // preview
  board = undef           // [w, h] board outline to ghost on the standoffs, or undef
) {
  top = drop + arm_t;
  bx0 = reach + wall + gap;               // board edge nearest the riser
  by1 = arm_w/2 - margin - shift;         // board edge nearest the arm (before mirroring)
  c   = is_undef(center) ? undef : [center[0], -abs(center[1])];   // off the line on the board's side
  xs  = is_undef(c) ? [bx0 + inset, bx0 + inset + hx] : [c[0] - hx/2, c[0] + hx/2];
  ys  = is_undef(c) ? [by1 - inset, by1 - inset - hy] : [c[1] + hy/2, c[1] - hy/2];
  h   = bar/2;
  lx1 = is_undef(link_x1) ? xs[0] + 0.65*hx : link_x1;
  // A board that hangs over the arm's line (as the amp does) keeps its low height: the rib
  // and the lower gusset shrink to fit under it, and the rib widens to the arm's full width.
  bx_near = xs[0] - inset;                 // board edge nearest the riser
  low  = ys[0] + inset > -arm_w/2 && bx_near < lx1;
  room = so_h - 0.5;                       // height under the board, above the plate
  rh   = low ? min(rib_h, room) : rib_h;
  rw   = low ? arm_w : rib_w;
  gs   = low ? min(8, room + max(0, bx_near - (reach + wall))) : 8;

  module box(p0, p1) translate(p0) cube(p1 - p0);
  module gusset(x, z, s, up) translate([x, arm_w/2, z]) rotate([90, 0, 0])
    linear_extrude(arm_w) polygon(up ? [[0, 0], [s, 0], [0, s]] : [[0, 0], [-s, 0], [0, -s]]);

  mirror([0, side > 0 ? 1 : 0, 0]) {
    difference() {
      union() {
        // arm and riser
        box([0, -arm_w/2, drop], [reach + wall, arm_w/2, top]);
        translate([0, 0, drop]) cylinder(d = arm_w, h = arm_t);
        box([reach, -arm_w/2, 0], [reach + wall, arm_w/2, top]);
        gusset(reach, drop, 8, false);
        gusset(reach + wall, plate_t, gs, true);
        // open frame through the standoff centers
        difference() {
          box([xs[0] - h, ys[1] - h, 0], [xs[1] + h, ys[0] + h, plate_t]);
          box([xs[0] + h, ys[1] + h, -1], [xs[1] - h, ys[0] - h, plate_t + 1]);
        }
        // link: a flat web from the riser foot to the frame, and a rib along its arm-side edge
        box([reach, min(ys[0] - h, -arm_w/2), 0], [lx1, arm_w/2, plate_t]);
        difference() {
          box([reach + wall, arm_w/2 - rw, plate_t], [lx1, arm_w/2, plate_t + rh]);
          translate([lx1, arm_w/2 + 1, plate_t]) rotate([90, 0, 0])
            linear_extrude(arm_w + 2) polygon([[0, 0], [0, rh + 1], [-(rh + 1), rh + 1]]);
        }
        // standoffs on wider bosses
        for (x = xs, y = ys) translate([x, y, 0]) {
          cylinder(d = boss_d, h = plate_t + 1.5);
          cylinder(d = so_d, h = plate_t + so_h);
        }
      }
      for (x = xs, y = ys) translate([x, y, -1]) {
        cylinder(d = clear, h = plate_t + so_h + 2);
        cylinder(d = nut_af/cos(30), h = nut_depth + 1, $fn = 6);   // nut pocket from below
      }
      translate([0, 0, drop - 1]) cylinder(d = hole_d, h = arm_t + 2);
    }
    if (!is_undef(board))
      %translate([(xs[0] + xs[1] - board[0])/2, (ys[0] + ys[1] - board[1])/2, plate_t + so_h])
        cube([board[0], board[1], 1.6]);
  }
  echo(str("holes at x ", xs, ", y ", [for (y = ys) side > 0 ? -y : y],
           "; board edge ", xs[0] - inset - (reach + wall), " mm past the riser; ", top, " mm tall"));
  if (low) echo(str("board over the arm: rib ", rh, " x ", rw, " mm, lower gusset ", gs, " mm, board ", plate_t + so_h, " mm up"));
  assert(bx_near > reach + wall, "the board runs into the riser");
}
