// Amp mount: the stereo Class D amp board (holes 62 x 85 mm) hangs off the arm on the
// opposite side from the Pi, stood upright (85 along the arm) and pulled in toward the arm
// so it clears the black port tube and the mirror's edge, as test-fitted. Its near edge
// passes over the arm's rib, so the rib drops and widens to fit under it
// and the board stays low in the dip. Nylon M3 screws through the
// standoffs into M3 nuts in the pockets underneath.
use <arm_mount.scad>

show_board = true;
$fn = 64;

arm_mount(
  hx = 85, hy = 62, inset = 4,            // 85 along the arm (measured); inset MEASURE
  center = [140.5, 24.7],                 // test fit, 1 mm further out so the longer board clears the riser
  so_h = 5, so_d = 7,                     // board 7 mm up; 5 mm clears the solder joints underneath
  clear = 3.4,                            // M3 clearance
  nut_af = 5.9, nut_depth = 2.6,          // M3 nut (5.5 across flats)
  boss_d = 10.5,
  side = 1,
  board = show_board ? [93, 70] : undef
);
