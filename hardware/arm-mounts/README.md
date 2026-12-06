# Arm mounts

Parts that hang boards off mounting holes in the Mirror's frame.

- `arm_mount.scad`: the shared module. An arm runs 90 mm from a mounting hole on the upper
  level, a riser drops 15 mm to the lower level, and an open frame of 8 mm bars carries the
  board on four standoffs. A flat web and a rib tie the riser to the frame. Nylon screws go
  down through the standoffs into nuts trapped in hex pockets underneath, so the frame lies
  flat. `side` picks which side of the arm the board hangs on, and `center` can place the
  hole pattern directly.
- `pi_mount.scad`: the Raspberry Pi 5 mount, v3 as printed. Pi holes 49 x 58, 4 mm
  standoffs, nylon **M2.5** screws and nuts, board on the -y side. Ported from the original
  manifold3d generator; same volume, bounding box and holes.
- `amp_mount.scad`: the stereo Class D amp (holes 62 x 85), on the other side of the arm
  from the Pi, stood upright (85 along the arm) and pulled in toward the arm, as
  test-fitted, so it clears the black port tube and the mirror's edge. It hangs over the
  arm's line, so the module keeps it low in the dip: 5 mm standoffs (board 7 mm up), with
  the rib cut to 4.5 mm but widened to the arm's full 10 mm, and the riser's lower gusset
  shrunk to fit under the board's edge. Nylon **M3** screws and nuts. `center` sets where
  the hole pattern sits; the 4 mm hole inset is a guess that only moves the preview.
- `flat_arm.scad`: a 2 mm strip with M3 holes at each end, printed at 45, 61 and 67 mm.

Render, for example: `openscad -o amp_mount.stl -D show_board=false amp_mount.scad`, or
`openscad -D pitch=61 -o flat_arm_61.stl flat_arm.scad`.

Print with the lower level on the bed. The arm sits 15 mm up and needs supports under it.
Drop a nut into each pocket before setting the mount down, then screw in from the top.
