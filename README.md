# pebble-speech

A small Windows program that turns a recording into text on your own PC. [Pebble](https://github.com/kryto412/Pebble) starts it for voice typing; it also works alone. It never uses the internet.

It is a command around [tinyasr](https://github.com/dkaraush/tinyasr), whose source is in the `tinyasr` folder (commit `8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0`; only the library type in its `Cargo.toml` was changed). Uzbek in Latin letters is written with sh, ch, o' and g'.

## Use

```
pebble-speech --models <folder> --file <sound.wav> --lang <auto|en|ru|uz|uz-Cyrl> [--threads 8] [--words "Pebble, Tashkent"]
```

The sound must be 16 kHz, mono, 16-bit. The folder needs these files from [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR), unpacked: `en-ru-uk.tzf`, `uz.tzf`, `silero_vad.onnx`, `tinylid.bin`.

## Build

```
cargo build --release
```

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). tinyasr is GPL-3.0-or-later with the additional permission in `tinyasr/LICENSE-EXCEPTION.md`.
