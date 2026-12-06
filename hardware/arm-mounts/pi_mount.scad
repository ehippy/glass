// Raspberry Pi 5 mount (v3, as printed): the Pi hangs off the arm on the -y side.
// Nylon M2.5 screws through the standoffs into M2.5 nuts in the pockets underneath.
use <arm_mount.scad>

show_board = true;
$fn = 64;

arm_mount(
  hx = 49, hy = 58, inset = 3.5,          // Pi 5 holes 49 x 58, 3.5 in from the edges
  so_h = 4, so_d = 6,
  clear = 2.8,                            // M2.5 clearance
  nut_af = 5.4, nut_depth = 2.4,          // M2.5 nut (5.0 across flats)
  boss_d = 9.5,
  link_x1 = 135,
  side = -1,
  board = show_board ? [56, 85] : undef
);
