// Flat arm: a 2 mm strip with an M3 clearance hole at each end and round ends.
// Printed at 45, 61 and 67 mm between the holes: openscad -D pitch=61 -o flat_arm_61.stl flat_arm.scad
pitch = 45;     // hole center to hole center
w     = 8;      // width; the ends are half-circles of this diameter
t     = 2;
hole  = 3.4;    // M3 clearance
$fn   = 64;

linear_extrude(t) difference() {
  hull() for (x = [0, pitch]) translate([x, 0]) circle(d = w);
  for (x = [0, pitch]) translate([x, 0]) circle(d = hole);
}
