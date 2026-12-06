# Wake word models

- `melspectrogram.onnx`, `embedding_model.onnx` and `test/hey_jarvis_v0.1.onnx` come from
  [openWakeWord](https://github.com/dscripka/openWakeWord) and are under its license terms; its
  pre-trained wake word models (`hey_jarvis`) are CC BY-NC-SA 4.0. See its README.
- `albedo.onnx`, `kagami.onnx` and `hey_tezca.onnx` were trained for this mirror with
  openWakeWord's `train.py` on synthetic Piper speech.
