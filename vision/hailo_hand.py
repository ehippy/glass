"""Hand landmarks on the Hailo-8: the camera's CPU-free answer to MediaPipe's hand landmarker.

Hailo publishes MediaPipe's hand landmark model compiled for the Hailo-8 (hand_landmark_lite) but
not its palm detector, so a hand is found the way MediaPipe Holistic finds one: from the body.
YOLOv8 pose (yolov8s_pose_h8, from Raspberry Pi's hailo-models) gives each arm's elbow and wrist;
a square past the wrist along the forearm, turned so the forearm points up, is the hand's crop.
Once the landmark model has a hand, the next frame's crop comes from its landmarks (MediaPipe's
own tracking), and the pose model only runs again when the hand is lost.

Both models share the Hailo with camera_ai.py's object detector through HailoRT's scheduler.
"""
import math
from pathlib import Path

import cv2
import numpy as np
from hailo_platform import (HEF, ConfigureParams, FormatType, HailoStreamInterface, InferVStreams,
                            InputVStreamParams, OutputVStreamParams)

POSE_MODEL = "/usr/share/hailo-models/yolov8s_pose_h8.hef"
LANDMARK_MODEL = "hand_landmark_lite.hef"   # in the gesture data directory
CROP = 224
POSE = 640
# COCO keypoints: (elbow, wrist) for the left and right arms
ARMS = ((7, 9), (8, 10))
# the landmarks MediaPipe frames the next crop around: the palm and the base of each finger
FRAME_POINTS = (0, 1, 2, 3, 5, 6, 9, 10, 13, 14, 17, 18)


class Network:
    """One HEF configured on a shared (scheduled) VDevice, with float outputs."""

    def __init__(self, device, path):
        hef = HEF(str(path))
        self.group = device.configure(hef, ConfigureParams.create_from_hef(hef, interface=HailoStreamInterface.PCIe))[0]
        self.input = hef.get_input_vstream_infos()[0]
        self.outputs = {o.name: o for o in hef.get_output_vstream_infos()}
        self.pipe = InferVStreams(
            self.group,
            InputVStreamParams.make(self.group, format_type=FormatType.UINT8),
            OutputVStreamParams.make(self.group, format_type=FormatType.FLOAT32),
        )
        self.pipe.__enter__()

    def __call__(self, image):
        return self.pipe.infer({self.input.name: image[None]})

    def close(self):
        self.pipe.__exit__(None, None, None)


def sigmoid(x):
    return 1 / (1 + np.exp(-x))


def letterbox(frame, size):
    h, w = frame.shape[:2]
    s = size / max(h, w)
    img = cv2.resize(frame, (round(w * s), round(h * s)))
    out = np.zeros((size, size, 3), np.uint8)
    y, x = (size - img.shape[0]) // 2, (size - img.shape[1]) // 2
    out[y:y + img.shape[0], x:x + img.shape[1]] = img
    return out, s, x, y


def decode_pose(outputs, threshold=0.4):
    """YOLOv8 pose's raw heads to the best person's 17 keypoints in the letterboxed 640 frame."""
    heads = {}
    for name, value in outputs.items():
        v = value[0]
        heads.setdefault(v.shape[0], {})[v.shape[-1]] = v
    best = None
    for grid, h in heads.items():
        stride = POSE / grid
        score = h[1][..., 0]
        if score.max() > 1 or score.min() < 0:
            score = sigmoid(score)
        ys, xs = np.nonzero(score >= threshold)
        for y, x in zip(ys, xs):
            if best is None or score[y, x] > best[0]:
                k = h[51][y, x].reshape(17, 3)
                points = np.stack([(k[:, 0] * 2 + x) * stride, (k[:, 1] * 2 + y) * stride, sigmoid(k[:, 2])], 1)
                bins = h[64][y, x].reshape(4, 16)
                dist = (np.exp(bins - bins.max(1, keepdims=True)) / np.exp(bins - bins.max(1, keepdims=True)).sum(1, keepdims=True)) @ np.arange(16)
                cx, cy = (x + 0.5) * stride, (y + 0.5) * stride
                box = (cx - dist[0] * stride, cy - dist[1] * stride, cx + dist[2] * stride, cy + dist[3] * stride)
                best = (float(score[y, x]), points, box)
    return best


def crop_matrix(center, size, up):
    """The affine map from a CROP x CROP square (fingers up) to the frame: center, side, up vector."""
    ux, uy = up
    rx, ry = -uy, ux
    k = size / CROP
    cx, cy = center
    return np.array([[rx * k, -ux * k, cx - size / 2 * (rx - ux)],
                     [ry * k, -uy * k, cy - size / 2 * (ry - uy)]], np.float32)


def unit(v):
    n = math.hypot(*v)
    return (v[0] / n, v[1] / n) if n > 1e-6 else (0.0, -1.0)


def crop_from_arm(elbow, wrist, person_height):
    """A hand's square past the wrist along the forearm (frame px)."""
    d = (wrist[0] - elbow[0], wrist[1] - elbow[1])
    forearm = math.hypot(*d)
    size = max(forearm * 1.4, person_height * 0.16)
    up = unit(d)
    center = (wrist[0] + up[0] * size * 0.32, wrist[1] + up[1] * size * 0.32)
    return center, size, up


def crop_from_landmarks(points):
    """MediaPipe's next crop from a hand's landmarks (frame px): the palm's box, turned so the
    wrist-to-middle-knuckle line points up, doubled and nudged toward the fingers."""
    up = unit((points[9][0] - points[0][0], points[9][1] - points[0][1]))
    right = (-up[1], up[0])
    sel = points[list(FRAME_POINTS), :2]
    a = sel @ np.array(right)
    b = sel @ np.array(up)
    size = max(a.max() - a.min(), b.max() - b.min()) * 2.0
    mid_a, mid_b = (a.max() + a.min()) / 2, (b.max() + b.min()) / 2 + 0.1 * size
    center = (mid_a * right[0] + mid_b * up[0], mid_a * right[1] + mid_b * up[1])
    return center, size, up


class HailoHands:
    def __init__(self, device, data: Path, presence=0.5):
        self.pose = Network(device, POSE_MODEL)
        self.landmarks = Network(device, data / LANDMARK_MODEL)
        names = sorted(self.landmarks.outputs)
        # fc1 is the 21x3 landmarks in crop px, fc3 the world landmarks, fc2 hand presence, fc4 handedness
        self.points_out = next(n for n in names if n.endswith("fc1"))
        self.score_out = next(n for n in names if n.endswith("fc2"))   # presence; fc4 is handedness
        self.presence = presence
        self.track = None      # the crop to look in next, from the last hand's landmarks
        self.counts = {"pose": 0, "landmarks": 0}

    def reset(self):
        self.track = None

    def close(self):
        self.landmarks.close()
        self.pose.close()

    def landmark(self, frame, crop):
        center, size, up = crop
        m = crop_matrix(center, size, up)
        image = cv2.warpAffine(frame, m, (CROP, CROP), flags=cv2.WARP_INVERSE_MAP | cv2.INTER_LINEAR,
                               borderMode=cv2.BORDER_CONSTANT)
        out = self.landmarks(cv2.cvtColor(image, cv2.COLOR_BGR2RGB))
        self.counts["landmarks"] += 1
        score = float(np.ravel(out[self.score_out])[0])
        if score > 1 or score < 0:
            score = float(sigmoid(score))
        raw = np.ravel(out[self.points_out]).reshape(21, 3)
        xy = np.c_[raw[:, :2], np.ones(21)] @ m.T
        return score, np.c_[xy, raw[:, 2]]

    def look(self, frame):
        """frame: the camera's BGR frame at full resolution (the crops come from it, sharp). The
        best hand's 21 landmarks (x, y, z) in frame px, or None."""
        if self.track is not None:
            score, points = self.landmark(frame, self.track)
            if score >= self.presence:
                self.track = crop_from_landmarks(points)
                return points
            self.track = None
        image, s, ox, oy = letterbox(frame, POSE)
        person = decode_pose(self.pose(cv2.cvtColor(image, cv2.COLOR_BGR2RGB)))
        self.counts["pose"] += 1
        if person is None:
            return None
        _, kp, box = person
        kp = kp.copy()
        kp[:, 0] = (kp[:, 0] - ox) / s
        kp[:, 1] = (kp[:, 1] - oy) / s
        height = (box[3] - box[1]) / s
        best = None
        for elbow, wrist in ARMS:
            if kp[elbow, 2] < 0.3 or kp[wrist, 2] < 0.3:
                continue
            score, points = self.landmark(frame, crop_from_arm(kp[elbow], kp[wrist], height))
            if score >= self.presence and (best is None or score > best[0]):
                best = (score, points)
        if best is None:
            return None
        self.track = crop_from_landmarks(best[1])
        return best[1]
