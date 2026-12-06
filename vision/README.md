# vision

What the mirror's camera sees. `camera_ai.py` reads the Arducam (USB, `/dev/video0`), runs YOLOv8s
on the Hailo-8 (`/usr/share/hailo-models/yolov8s_h8.hef`, from Raspberry Pi's `hailo-all`; ~13 ms
per look), and keeps a **Camera sees** list widget (`sender/vision/sees`) on the glass through
glassd's widget API: the 80 COCO kinds of thing ("People 2", "Chairs 2", "TV 1"), most numerous
first, or "Too dark to see" / "Nothing I know". Something counts once it's been seen in 2 of the
last 6 looks (it looks twice a second), so a person half lost in a dark frame doesn't flicker it.
The widget has a 90 s TTL and is renewed while this runs, so it goes away if this stops.

On the Arducam, the service uses `v4l2-ctl` to let auto exposure lower the
frame rate in dim rooms. It reapplies the setting each time it opens the camera.

On glass-pi it runs as a user service (about 2-3% CPU):

    cp ~/glass/vision/glass-vision.service ~/.config/systemd/user/
    systemctl --user daemon-reload && systemctl --user enable --now glass-vision
    tail -f ~/glass/glassd/logs/vision.log

`python3 camera_ai.py --once` looks once and prints what it sees, sending nothing. "Hide the camera
widget" hides it like any other widget; stopping the service removes it.

## Presence wake

The same camera sends glassd one local presence report per look. With
`[screen].presence_wake` enabled and the native brain running, a person in the
center half of the frame, at least a quarter of its height, wakes the screen
after one second of positive reports. The screen goes dark after 10 minutes of
confirmed vacancy and inactivity. The presence timeout waits while mirror
video is full screen. Tune the camera zone with `--wake-zone-width` and
`--wake-min-height` in the vision service's command line.

During `[notify].quiet_hours` (22:30–07:00 in the checked-in config), presence
leaves the screen dark. Voice and button controls can still turn it on.
An explicit screen-off holds until the camera confirms the zone has been empty
for three seconds. Low light without a detection, or a stalled camera, leaves
presence unknown and restores the ordinary ambient timeout. The presence API
uses only a status value, even if the Camera sees widget is hidden.

## Gesture control

When the local kiosk is awake and a person is in the presence zone, the
camera adds hand tracking on every camera frame it can keep up with (about
15 a second on the Pi; the log prints the rate every 30 seconds). Presence
and object detection continue at their normal cadence. Step away or turn off
the display to return to the slower camera mode.

Hand tracking is off until you say "gestures on" ("turn on hand tracking", "gesture
mode"): tracking hands is most of the camera's work and loads the Pi. It turns
itself off after five minutes without a hand in view, or when you say "gestures
off". While it's on, the camera tracks every frame it can.

Gestures stay off until you hold up an open hand, palm to the glass, fingers
straight and thumb out, for about half a second. Then a ghostly pixel copy of
your hand follows your knuckles (they hold still while your fingers pinch), its
thumb and index tips on the point it aims at, and snaps toward the widget under
it. Pinch on a widget to pick it up: the places it can go are outlined,
the one under your hand lights up (the shelf's left third, middle third for the
whole shelf, or right third), and opening your fingers drops it there. A widget
already in that place swaps into the one you took it from. The move is the same
pin she makes when asked by voice. Drop it where it was to put it back. Make a fist
for half a second, or lose the hand for two seconds, and gestures turn off
again until the next open palm.

With the debug widget showing, its first rows say what gestures are doing and
the frame rates: the display's, and while a hand is up the camera's, the hand
updates reaching the page, and how long each look takes on the Hailo (or CPU).

The tracker runs on the Pi and sends the kiosk only the cursor, the pinch and
open-palm and fist state, the hand's landmark coordinates (for the pixel hand),
and the frame rates.

Hand tracking runs on the Hailo-8 (`hailo_hand.py`). Hailo compiles MediaPipe's
hand landmark model for the Hailo-8 but not its palm detector, so a hand is
found from the body: YOLOv8 pose (`yolov8s_pose_h8.hef` from `hailo-models`)
gives each elbow and wrist, a square past the wrist along the forearm is the
crop, and once the landmark model has the hand, the next crop comes from its
landmarks, as MediaPipe does. HailoRT's scheduler shares the Hailo between the
object detector, the pose model and the landmark model. A tracked look takes
about 7 ms, and the camera process uses about a quarter of a core while
tracking (more than a whole core with MediaPipe on the CPU). Frames come
from the camera as JPEGs and are decoded at half size (960x540), all the
detector and the hand models need; a still for `describe_camera` is the
camera's own full-resolution JPEG. The rate is the
camera's: in a dim room it lengthens its exposure and gives 15 frames a second.
To provision the landmark model on the Pi:

    curl -fSL https://hailo-model-zoo.s3.eu-west-2.amazonaws.com/ModelZoo/Compiled/v2.17.0/hailo8/hand_landmark_lite.hef \
      -o "$HOME/.local/share/glass-gesture/hand_landmark_lite.hef"

Without it, or if the Hailo models fail to load, the tracker falls back to
MediaPipe on the CPU, with the system OpenCV and NumPy alongside an isolated
MediaPipe install. To provision that:

    data="$HOME/.local/share/glass-gesture"
    mkdir -p "$data"
    python3 -m pip install --target "$data/python" --no-deps mediapipe==1.3.0 absl-py flatbuffers sounddevice
    python3 -m pip install --target "$data/python" matplotlib
    curl -fSL https://storage.googleapis.com/mediapipe-models/hand_landmarker/hand_landmarker/float16/1/hand_landmarker.task -o "$data/hand_landmarker.task.download"
    mv "$data/hand_landmarker.task.download" "$data/hand_landmarker.task"
    systemctl --user restart glass-vision

If the model or runtime is unavailable, the camera continues to report
presence and serve stills. Its log records the tracker startup error.

## Describe the camera

Say “Albedo, what do you see?” or “Albedo, look around.” The camera service
hands glassd one fresh JPEG through a user-only Unix socket. glassd sends it
to the configured `[lemonade].vision_model` on the home inference server and
reads the description aloud. Presence detection never sends frames to the
model. The frame and description are excluded from Glass's conversation and
replay logs.

The local kiosk shows the same 1920 × 1080 still for 20 seconds. The camera
uses its full-resolution MJPEG mode and downsamples frames for Hailo detection. Say “Albedo, take a
picture” to show a fresh still without requesting a description. Previews go
to the mirror's loopback kiosk connection and are cleared on dismiss, screen
off, or disconnect.

Ask “Albedo, describe what you see briefly” for one sentence, or “Albedo,
describe what you see in detail” for up to five short sentences. “What do you
see?” follows `[lemonade].vision_detail` (`brief`, `standard`, or `detailed`).

Descriptions focus on people, visible posture and clothing, and portable
objects that stand out. Permanent room features are used as landmarks.
Glass describes the current still without claiming what changed over time.
