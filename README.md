# A compiler for a music language

A small language for writing music as code: notes in compact notation blocks
(`{| c4:8 d e f g:2 |}`), combined and transformed by ordinary functions in a
subset of Lean 4. Programs compile to a minimal **Score IR** (`.sir`), which
the back ends turn into MIDI, LilyPond / PDF previews, WAV files or live
playback.

```
source -> AST -> typed AST -> Music IR -> Score IR -> MIDI / LilyPond / WAV / play
```

Status: the Score IR, its back ends and a MusicXML importer work; the source
language is designed (`docs/language.md`, `docs/grammar.md`) and its front end
is next. The music-theory library is prototyped in Lean under `lean/`.

## Build

Needs Rust (edition 2024, i.e. 1.85 or newer) and a C compiler (the audio
shim around the vendored miniaudio is compiled by `build.rs`). The SoundFont
and miniaudio are in `third_party/`; nothing is downloaded. Linux, macOS and
Windows.

```sh
cargo build --release          # binaries in target/release/
cargo test --workspace
```

Optional: `lilypond` on `PATH` (or `CALLIOPE_LILYPOND`) for PDF, SVG and PNG
output.

## Use

```sh
calliope check docs/examples/scoreir/01_scale.sir      # validate
calliope fmt   score.sir                              # canonical form
calliope build score.sir -o score.mid                 # also .ly .pdf .svg .png .wav
calliope play  score.sir --from 2                     # play from score time 2
calliope-mxl   piece.mxl -o piece.sir                 # import MusicXML
```

`scripts/build-corpus.sh` imports every piece in `corpus/musicxml/`
(git-ignored) and builds `.sir`, `.ly`, `.pdf` and `.wav` incrementally into
`corpus/out/`.

## Lean prototype

```sh
cd lean && lake build          # Lean v4.36.0 via elan; checks proofs and examples
./check-subset.sh              # Theory/ stays within the portable subset
```

## Layout

| Path | Contents |
|---|---|
| `src/` | Score IR (parse, print, validate) and back ends |
| `crates/musicxml/` | MusicXML importer (`calliope-mxl`) |
| `lean/` | music-theory library (`Theory/`) and its proofs (`Proofs/`) |
| `docs/` | design: `language.md`, `grammar.md`, `scoreir.md`, `targets.md`, `musicxml.md` |
| `third_party/` | miniaudio, GeneralUser GS SoundFont |
