#!/usr/bin/env python3
"""What the mirror's camera sees, as a widget: the Arducam, YOLOv8s on the Hailo-8, and a
"Camera sees" list on the glass (sender/vision/sees) through glassd's widget API.

It keeps the camera and the Hailo open and looks a couple of times a second (an inference is
~13 ms on the Hailo; the camera and the resize are most of the cost). The widget is sent when what
it sees changes, and renewed before its TTL runs out, so it disappears if this stops.

    python3 camera_ai.py                 # runs until stopped (glass-vision.service)
    python3 camera_ai.py --once          # one look, printed, nothing sent

Requests from the mirror itself act as the owner (glassd [api] trust_localhost): no token.
"""
import argparse, http.client, json, os, socket, subprocess, time, urllib.parse, urllib.request
from pathlib import Path
from collections import Counter, deque

import cv2
import numpy as np

MODEL = "/usr/share/hailo-models/yolov8s_h8.hef"   # from Raspberry Pi's hailo-models
# the 80 COCO classes YOLOv8 was trained on, in its output order
COCO = ["person", "bicycle", "car", "motorcycle", "airplane", "bus", "train", "truck", "boat", "traffic light",
        "fire hydrant", "stop sign", "parking meter", "bench", "bird", "cat", "dog", "horse", "sheep", "cow",
        "elephant", "bear", "zebra", "giraffe", "backpack", "umbrella", "handbag", "tie", "suitcase", "frisbee",
        "skis", "snowboard", "sports ball", "kite", "baseball bat", "baseball glove", "skateboard", "surfboard",
        "tennis racket", "bottle", "wine glass", "cup", "fork", "knife", "spoon", "bowl", "banana", "apple",
        "sandwich", "orange", "broccoli", "carrot", "hot dog", "pizza", "donut", "cake", "chair", "couch",
        "potted plant", "bed", "dining table", "toilet", "tv", "laptop", "mouse", "remote", "keyboard",
        "cell phone", "microwave", "oven", "toaster", "sink", "refrigerator", "book", "clock", "vase",
        "scissors", "teddy bear", "hair drier", "toothbrush"]
PLURAL = {"person": "people", "mouse": "mice", "knife": "knives", "skis": "skis", "scissors": "scissors",
          "sheep": "sheep", "couch": "couches", "bus": "buses", "glass": "glasses", "bench": "benches",
          "sandwich": "sandwiches", "toothbrush": "toothbrushes", "wine glass": "wine glasses"}
DARK = 14          # mean brightness (0-255) under which it can't see anything worth naming
TTL = 90           # seconds the widget lives without a renewal
WINDOW, SEEN = 6, 2   # something counts once seen in SEEN of the last WINDOW looks (~3 s), at its
                      # most numerous there: a person half lost in a dark frame doesn't flicker the card
RENEW = 45
HAND_GONE = 0.3   # seconds without a hand before the page is told it's gone
MAX_SNAPSHOT_BYTES = 2 * 1024 * 1024  # matches glassd's camera socket limit


def letterbox(frame, size):
    """The frame scaled to fit a size x size square, centered on black (what YOLO was trained on)."""
    h, w = frame.shape[:2]
    s = size / max(h, w)
    img = cv2.resize(frame, (round(w * s), round(h * s)))
    out = np.zeros((size, size, 3), np.uint8)
    y, x = (size - img.shape[0]) // 2, (size - img.shape[1]) // 2
    out[y:y + img.shape[0], x:x + img.shape[1]] = img
    return out


def open_camera(index):
    cap = cv2.VideoCapture(index, cv2.CAP_V4L2)
    # The Arducam's full-resolution MJPEG mode keeps USB bandwidth down.
    cap.set(cv2.CAP_PROP_FOURCC, cv2.VideoWriter_fourcc(*"MJPG"))
    cap.set(cv2.CAP_PROP_FRAME_WIDTH, 1920)
    cap.set(cv2.CAP_PROP_FRAME_HEIGHT, 1080)
    cap.set(cv2.CAP_PROP_BUFFERSIZE, 1)
    if cap.isOpened():
        # UVC can trade frame rate for a longer auto exposure in low light.
        try:
            result = subprocess.run(
                ["v4l2-ctl", "-d", f"/dev/video{index}", "--set-ctrl=exposure_dynamic_framerate=1"],
                capture_output=True, text=True, timeout=2,
            )
            if result.returncode:
                print(f"camera: low-light auto exposure unavailable: {result.stderr.strip()}", flush=True)
        except (OSError, subprocess.TimeoutExpired) as error:
            print(f"camera: low-light auto exposure unavailable: {error}", flush=True)
    # The frames as the camera's own JPEGs (read_frame decodes them at half size): a full 1080p
    # decode cost ~13 ms a frame on the Pi, half size ~7, and a still can be the JPEG itself.
    cap.set(cv2.CAP_PROP_CONVERT_RGB, 0)
    return cap


def read_frame(cap):
    """(ok, frame, jpeg): the frame decoded at half size (960x540) from the camera's JPEG, and the
    JPEG; or, if the capture hands back decoded frames after all, that frame and no JPEG."""
    ok, data = cap.read()
    if not ok or data is None:
        return False, None, None
    if data.ndim == 2 and data.shape[0] == 1 and data.dtype == np.uint8:
        jpeg = data.ravel()
        frame = cv2.imdecode(jpeg, cv2.IMREAD_REDUCED_COLOR_2)
        return frame is not None, frame, jpeg
    return True, data, None


def snapshot_listener():
    """Accept local snapshot requests from glassd without exposing an HTTP camera feed."""
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    if not runtime:
        return None
    path = Path(runtime) / "glass-vision.sock"
    listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        path.unlink(missing_ok=True)
        listener.bind(str(path))
        path.chmod(0o600)
        listener.listen(1)
        listener.setblocking(False)
        return listener
    except OSError as error:
        listener.close()
        print(f"snapshot listener: {error}", flush=True)
        return None


def serve_snapshot(listener, frame, camera_jpeg=None):
    """JPEG encoding only happens when a requester is waiting for this frame. The camera's own
    full-resolution JPEG goes as it is when it's a complete one: some UVC cameras leave out the
    Huffman tables (a DHT segment), which strict decoders refuse, and those frames are re-encoded."""
    try:
        client, _ = listener.accept()
    except BlockingIOError:
        return
    with client:
        client.settimeout(0.5)
        try:
            if camera_jpeg is not None and camera_jpeg.nbytes <= MAX_SNAPSHOT_BYTES:
                raw = camera_jpeg.tobytes()
                if raw[:2] == b"\xff\xd8" and b"\xff\xc4" in raw[:4096]:
                    client.sendall(raw)
                    return
            for quality in (92, 82, 70):
                ok, jpeg = cv2.imencode(".jpg", frame, [cv2.IMWRITE_JPEG_QUALITY, quality])
                if ok and jpeg.nbytes <= MAX_SNAPSHOT_BYTES:
                    client.sendall(jpeg.tobytes())
                    return
            print("snapshot: JPEG did not fit the camera socket limit", flush=True)
        except OSError as error:
            print(f"snapshot delivery: {error}", flush=True)


def presence_status(people, frame_shape, size, threshold, zone_width, min_height, dark):
    """Hailo boxes are normalized ymin,xmin,ymax,xmax in the letterboxed input."""
    height, width = frame_shape[:2]
    content_width = round(width * size / max(height, width))
    content_height = round(height * size / max(height, width))
    left = (size - content_width) // 2
    top = (size - content_height) // 2
    for detection in people:
        ymin, xmin, ymax, xmax, score = detection[:5]
        if not score >= threshold:
            continue
        center = ((xmin + xmax) * size / 2 - left) / content_width
        visible_height = min(ymax * size, top + content_height) - max(ymin * size, top)
        if abs(center - 0.5) <= zone_width / 2 and visible_height >= min_height * content_height:
            return "present"
    return "unknown" if dark else "vacant"


def fraction(value):
    number = float(value)
    if not 0 < number <= 1:
        raise argparse.ArgumentTypeError("expected a fraction in (0, 1]")
    return number


def send_presence(url, status):
    return post_json(url, "presence", {"status": status}) == "gesture"


class Poster:
    """One kept-alive connection to glassd for the gesture stream: a new socket per frame is waste."""
    def __init__(self, url):
        self.url = urllib.parse.urlsplit(url)
        self.conn = None

    def post(self, endpoint, payload):
        body = json.dumps(payload).encode()
        for attempt in (0, 1):
            if self.conn is None:
                self.conn = http.client.HTTPConnection(self.url.hostname, self.url.port or 80, timeout=0.5)
            try:
                self.conn.request("POST", f"/api/{endpoint}", body, {"Content-Type": "application/json"})
                response = self.conn.getresponse()
                response.read()
                if response.status >= 400:
                    raise OSError(f"{endpoint}: HTTP {response.status}")
                return
            except (OSError, http.client.HTTPException):
                self.conn.close()
                self.conn = None
                if attempt:
                    raise


def post_json(url, endpoint, payload):
    body = json.dumps(payload).encode()
    req = urllib.request.Request(f"{url}/api/{endpoint}", data=body, method="POST",
                                 headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=0.5) as response:
        return response.headers.get("X-Glass-Vision-Mode")


# how a few classes read on the glass
SAY = {"tv": "TV", "cell phone": "Phone", "dining table": "Table", "potted plant": "Plant", "sports ball": "Ball",
       "hair drier": "Hair dryer", "teddy bear": "Teddy bear"}


def named(label, n):
    if label in SAY:
        word = SAY[label] + ("s" if n > 1 and not SAY[label].endswith("s") else "")
    else:
        word = PLURAL.get(label, label + "s") if n > 1 else label
    return word[0].upper() + word[1:]


def rows(counts, dark):
    """The widget's rows: what it sees, most numerous first; or why it sees nothing."""
    if dark:
        return [{"text": "Too dark to see"}]
    if not counts:
        return [{"text": "Nothing I know"}]
    return [{"text": named(label, n), "value": str(n)} for label, n in counts.most_common(5)]


def send(url, items):
    body = json.dumps({"kind": "list", "label": "Camera sees", "items": items, "ttl": TTL, "icon": "eye"}).encode()
    req = urllib.request.Request(f"{url}/api/widgets/vision/sees", data=body, method="PUT",
                                 headers={"Content-Type": "application/json"})
    urllib.request.urlopen(req, timeout=5).read()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--url", default="http://localhost:8000", help="glassd")
    ap.add_argument("--camera", type=int, default=0)
    ap.add_argument("--every", type=float, default=0.5, help="seconds between looks")
    ap.add_argument("--threshold", type=float, default=0.45, help="detection confidence to count")
    ap.add_argument("--wake-zone-width", type=fraction, default=0.5,
                    help="center fraction of frame width used for presence")
    ap.add_argument("--wake-min-height", type=fraction, default=0.25,
                    help="minimum person height as a fraction of frame height")
    ap.add_argument("--once", action="store_true", help="look once, print, send nothing")
    a = ap.parse_args()

    snapshots = None if a.once else snapshot_listener()
    tracker = None
    if not a.once:
        # The HailoRT tracer reads this when the SDK loads.
        os.environ.setdefault("HAILO_MONITOR", "1")
    from hailo_platform import (VDevice, HEF, ConfigureParams, InputVStreamParams, OutputVStreamParams,
                                InferVStreams, HailoStreamInterface, FormatType, HailoSchedulingAlgorithm)

    hef = HEF(MODEL)
    # HailoRT's scheduler shares the Hailo between the object detector and the hand models
    params = VDevice.create_params()
    params.scheduling_algorithm = HailoSchedulingAlgorithm.ROUND_ROBIN
    with VDevice(params) as dev:
        if not a.once:
            from hand_tracking import HandTracker

            try:
                tracker = HandTracker(Path.home() / ".local/share/glass-gesture", dev)
            except Exception as error:
                print(f"camera: hand tracking unavailable: {error}", flush=True)
        ng = dev.configure(hef, ConfigureParams.create_from_hef(hef, interface=HailoStreamInterface.PCIe))[0]
        iinfo, oinfo = hef.get_input_vstream_infos()[0], hef.get_output_vstream_infos()[0]
        size = iinfo.shape[0]
        cap = open_camera(a.camera)
        ip = InputVStreamParams.make(ng, format_type=FormatType.UINT8)
        op = OutputVStreamParams.make(ng, format_type=FormatType.FLOAT32)
        last, sent_at, recent = None, 0.0, []
        retry_presence_at = 0.0
        next_detection = 0.0
        gesture_mode = False
        hand_visible = False
        gestures = Poster(a.url)
        looks, counted_at, lost_at = 0, 0.0, None
        frame_times = deque(maxlen=30)   # when the last frames arrived: the camera's rate
        # scheduled network groups run without being activated
        with InferVStreams(ng, ip, op) as pipe:
            while True:
                # Drain queued frames after the slower ambient interval.
                if not gesture_mode:
                    for _ in range(2):
                        cap.grab()
                ok, frame, jpeg = read_frame(cap)
                if not ok:
                    print("camera: no frame; reopening", flush=True)
                    gesture_mode = hand_visible = False
                    if tracker:
                        tracker.reset()
                    cap.release()
                    time.sleep(2)
                    cap = open_camera(a.camera)
                    continue
                frame_times.append(time.monotonic())
                if snapshots is not None:
                    serve_snapshot(snapshots, frame, jpeg)
                full = frame   # the hand crops come from the sharp full-resolution frame
                now = time.monotonic()
                detect = now >= next_detection
                # the small RGB frame is for the object detector and the CPU hand tracker; the
                # Hailo's hand models crop the full frame themselves, so most frames skip it
                rgb = None
                if detect or (gesture_mode and tracker is not None and tracker.source.name == "cpu"):
                    # Keep object detection at its usual input size, with the full camera field of view.
                    if frame.shape[1] > size:
                        height = round(frame.shape[0] * size / frame.shape[1])
                        frame = cv2.resize(frame, (size, height), interpolation=cv2.INTER_AREA)
                    rgb = cv2.cvtColor(frame, cv2.COLOR_BGR2RGB)
                if detect:
                    next_detection = now + a.every
                    dark = float(frame.mean()) < DARK
                    img = letterbox(rgb, size)[None]
                    per_class = pipe.infer({iinfo.name: img})[oinfo.name][0]
                    counts = Counter({COCO[c]: int((np.asarray(d)[:, 4] >= a.threshold).sum())
                                      for c, d in enumerate(per_class) if c < len(COCO) and len(d)})
                    counts = +counts   # drop zeros
                    recent = (recent + [(counts, dark)])[-WINDOW:]
                    if not a.once:
                        seen = Counter(label for c, _ in recent for label in c)
                        counts = Counter({label: max(c[label] for c, _ in recent) for label, k in seen.items() if k >= SEEN})
                        dark = sum(d for _, d in recent) > len(recent) / 2
                    items = rows(counts, dark)
                    if a.once:
                        print(json.dumps(items))
                        return
                    if now >= retry_presence_at:
                        status = presence_status(per_class[0], frame.shape, size, a.threshold,
                                                 a.wake_zone_width, a.wake_min_height, dark)
                        try:
                            gesture_mode = send_presence(a.url, status) and tracker is not None
                        except OSError as e:
                            gesture_mode = False
                            print(f"glassd presence: {e}", flush=True)
                            retry_presence_at = now + 5
                    if items != last or now - sent_at > RENEW:
                        try:
                            send(a.url, items)
                            if items != last:
                                print("sees:", ", ".join(f"{r['text']} {r.get('value', '')}".strip() for r in items), flush=True)
                            last, sent_at = items, now
                        except Exception as e:
                            print(f"glassd: {e}", flush=True)

                if gesture_mode:
                    try:
                        looked = time.monotonic()
                        hand = tracker.look(rgb, full)
                        look_ms = (time.monotonic() - looked) * 1000
                    except Exception as error:
                        print(f"camera: hand tracking stopped: {error}", flush=True)
                        gesture_mode = False
                        tracker = None
                    else:
                        if not looks:
                            counted_at = now
                        looks += 1
                        if hand is not None:
                            lost_at = None
                            # for the debug widget's frame rates
                            hand.update(fps=round((len(frame_times) - 1) / max(1e-3, frame_times[-1] - frame_times[0]), 1)
                                        if len(frame_times) > 1 else None,
                                        ms=round(look_ms, 1), source=tracker.source.name)
                        elif hand_visible:
                            lost_at = lost_at or now
                        # a frame or two without the hand (blur, a turned wrist) isn't losing
                        # it: the page holds the cursor, and a drag, until it's gone a while
                        if hand is not None or (hand_visible and now - lost_at >= HAND_GONE):
                            try:
                                gestures.post("gesture", {"hand": hand})
                            except OSError as error:
                                print(f"glassd gesture: {error}", flush=True)
                                gesture_mode = False
                            hand_visible = hand is not None
                        if now - counted_at >= 30:
                            print(f"gesture: {looks / (now - counted_at):.1f} looks/s; {tracker.tally()}", flush=True)
                            looks, counted_at = 0, now
                if not gesture_mode:
                    looks, counted_at, lost_at = 0, now, None
                    if tracker:
                        tracker.reset()
                    if hand_visible:
                        try:
                            gestures.post("gesture", {"hand": None})
                        except OSError:
                            pass
                        hand_visible = False
                # gesture mode takes every frame it can (the camera is 30 fps); ambient waits for the next look
                if not gesture_mode:
                    time.sleep(max(0, next_detection - time.monotonic()))

if __name__ == "__main__":
    main()
