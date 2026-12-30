# Third-party parts of the voices

Perch includes [loqui-g2p](https://github.com/Awakened-Labs/loqui), which turns English text into sounds. It is MIT licensed, copyright 2026 Awakened Labs Inc. It contains:

- Pronunciation lists and rules from [misaki](https://github.com/hexgrad/misaki), under the [Apache License 2.0](licenses/Apache-2.0.txt).
- Models for unknown words from [PeterReid](https://huggingface.co/PeterReid/graphemes_to_phonemes_en_us), under the [Apache License 2.0](licenses/Apache-2.0.txt).
- Word splitting rules from [spaCy](https://github.com/explosion/spaCy), MIT licensed, copyright 2016-2026 ExplosionAI GmbH, 2016 spaCy GmbH, 2015 Matthew Honnibal.

These are downloaded only when someone chooses a natural voice:

- [Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M) and its voices, under the Apache License 2.0, as packaged by [kokoro-onnx](https://github.com/thewh1teagle/kokoro-onnx).
- [ONNX Runtime](https://github.com/microsoft/onnxruntime) from Microsoft, MIT licensed.

Perch checks each download against a fixed SHA-256 hash in [download.rs](../src/platform/speech/download.rs).
