"""Local hand landmarks (on the Hailo, or MediaPipe on the CPU) reduced to a mirrored cursor,
a pinch, an open palm and a fist."""
import math
from pathlib import Path
import sys
import time
from collections import namedtuple

Point = namedtuple("Point", "x y")
KNUCKLES = (5, 9, 13, 17)
# the part of the camera image (normalized) that spans the display; x is mirrored
REACH_X = (0.15, 0.85)
REACH_Y = (0.18, 0.80)


class MediaPipeHands:
    """MediaPipe's hand landmarker on the CPU (~45 ms a look on the Pi 5): the fallback."""
    name = "cpu"

    def __init__(self, data: Path):
        sys.path.append(str(data / "python"))
        import mediapipe as mp

        self.mp = mp
        self.detector = mp.tasks.vision.HandLandmarker.create_from_options(
            mp.tasks.vision.HandLandmarkerOptions(
                base_options=mp.tasks.BaseOptions(model_asset_path=str(data / "hand_landmarker.task")),
                running_mode=mp.tasks.vision.RunningMode.VIDEO,
                num_hands=1,
                # once it has a hand, keep it through blur and a turned wrist rather than drop
                # it and wait for the palm detector to find it again (MediaPipe's default is 0.5)
                min_hand_presence_confidence=0.3,
                min_tracking_confidence=0.3,
            )
        )

    def reset(self):
        pass

    def look(self, rgb, full_bgr):
        """21 landmarks normalized to the frame, or None."""
        image = self.mp.Image(image_format=self.mp.ImageFormat.SRGB, data=rgb)
        hands = self.detector.detect_for_video(image, time.monotonic_ns() // 1_000_000)
        # One hand: with room for two, MediaPipe reruns its palm detector on every frame
        # looking for the second, which halves the frame rate.
        if not hands.hand_landmarks:
            return None
        return [(p.x, p.y) for p in hands.hand_landmarks[0]]


class HailoHandSource:
    """The Hailo's pose and hand landmark models (hailo_hand.py): a few ms a look, off the CPU."""
    name = "hailo"

    def __init__(self, device, data: Path):
        from hailo_hand import HailoHands

        self.hands = HailoHands(device, data)

    def reset(self):
        self.hands.reset()

    def look(self, rgb, full_bgr):
        points = self.hands.look(full_bgr)
        if points is None:
            return None
        height, width = full_bgr.shape[:2]
        return [(x / width, y / height) for x, y, _ in points]


class HandTracker:
    """Hand landmarks, from the Hailo when it can run them, reduced to the cursor, pinch, open
    palm and fist that gesture.js reads."""

    def __init__(self, data: Path, device=None):
        self.source = None
        if device is not None and (data / "hand_landmark_lite.hef").exists():
            try:
                self.source = HailoHandSource(device, data)
            except Exception as error:
                print(f"camera: Hailo hand tracking unavailable, using the CPU: {error}", flush=True)
        if self.source is None:
            self.source = MediaPipeHands(data)
        print(f"camera: hand tracking on the {self.source.name}", flush=True)
        self.pinched = False
        # why looks came back empty, for the log: seen, no hand, or a hand pointing down
        self.counts = {"seen": 0, "none": 0, "down": 0}

    def reset(self):
        self.pinched = False
        self.source.reset()

    def tally(self):
        """The share of looks since the last tally that saw a hand, found none, or found it down."""
        total = sum(self.counts.values()) or 1
        line = ", ".join(f"{k} {v * 100 // total}%" for k, v in self.counts.items())
        self.counts = dict.fromkeys(self.counts, 0)
        return f"{self.source.name}: {line}"

    def look(self, rgb, full_bgr):
        found = self.source.look(rgb, full_bgr)
        if found is None:
            self.counts["none"] += 1
            # the pinch state stays: a dropped frame mid-drag mustn't need a tighter pinch to resume
            return None
        points = [Point(x, y) for x, y in found]
        wrist, thumb, index, palm = points[0], points[4], points[8], points[9]
        height, width = full_bgr.shape[:2]

        def distance(a, b):
            return math.hypot((a.x - b.x) * width, (a.y - b.y) * height)

        scale = distance(wrist, palm)
        # a hand hanging at your side isn't pointing at the glass; a raised one tipped forward
        # to pinch still is, so only fingers clearly below the wrist count as down
        if scale < 1 or (palm.y - wrist.y) * height > 0.4 * scale:
            self.counts["down"] += 1
            return None
        self.counts["seen"] += 1
        ratio = distance(thumb, index) / scale
        self.pinched = ratio < (0.50 if self.pinched else 0.35)
        # An open palm (four fingers straight, thumb out) is what turns gestures on: each
        # fingertip well past its middle joint from the wrist.
        straight = all(distance(wrist, points[tip]) > 1.15 * distance(wrist, points[tip - 2])
                       for tip in (8, 12, 16, 20))
        # a fist (every fingertip curled in nearer the wrist than its middle joint) turns them off
        fist = all(distance(wrist, points[tip]) < distance(wrist, points[tip - 2]) for tip in (8, 12, 16, 20))
        opened = straight and not self.pinched and distance(thumb, points[5]) / scale > 0.6
        # The cursor follows the knuckles, which hold still while the fingers pinch: the
        # fingertips, or even the point between them, drop as they close.
        x = sum(points[k].x for k in KNUCKLES) / len(KNUCKLES)
        y = sum(points[k].y for k in KNUCKLES) / len(KNUCKLES)
        # A comfortable reach near the center of the camera image spans the display.
        return {
            "x": clamp((REACH_X[1] - x) / (REACH_X[1] - REACH_X[0])),
            "y": clamp((y - REACH_Y[0]) / (REACH_Y[1] - REACH_Y[0])),
            "pinched": self.pinched,
            "open": opened,
            "fist": fist,
            "pinch": round(ratio, 2),
            # the landmarks as the camera saw them, for the debug view's skeleton
            "points": [[round(clamp(p.x), 3), round(clamp(p.y), 3)] for p in points],
        }




def clamp(v):
    return min(1, max(0, v))
