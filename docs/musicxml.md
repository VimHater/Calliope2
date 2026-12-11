# MusicXML importer

Status: phase 1 implemented · 2026-12-11 · crate: `crates/musicxml` (`calliope-musicxml`)

Purpose: test whether the Score IR can hold the **sound** of real pieces
(`scoreir.md` §3). The importer reads a MusicXML score and writes what it
sounds like as Score IR; everything it cannot write exactly is counted in a
report. Later the same crate will produce `.cal` source and be exposed as
`calliope import`; for now it is a separate binary so the main compiler does not
depend on XML or ZIP code.

```
calliope-mxl piece.mxl -o piece.sir      # import; report to stderr
calliope-mxl piece.mxl --report          # report only
```

Library: `calliope_musicxml::import(&bytes) -> Result<Import { score, report }, Error>`.
The returned score is validated; an invariant violation is an importer bug
(`Error::Invalid`).

## Mapping (phase 1)

| MusicXML | Score IR |
|---|---|
| `<part>`, `<part-name>` | `part` (names made distinct) |
| `<midi-instrument>` program / channel 10 | `instr` (table name when the GM program has one; `drums`) |
| `<voice>` | one `voice` per MusicXML voice of a part, plus extra voices for invariant 5 (below) |
| `<staff>` | the voice's staff: where most of its notes are (`staff1`, `staff2`); one-staff parts have none |
| `<note>` with `<pitch>` | a note at its **sounding** pitch (`<transpose>` applied; pitches under an 8va line are already sounding) |
| `<chord/>` | same onset as the previous note |
| `<tie>` start / stop | one merged note |
| `<time-modification>` | nothing: durations in divisions are already exact (`1/12`) |
| `<backup>`, `<forward>` | move the measure clock |
| repeats `\|: :\|`, voltas | written out in playing order |
| `<metronome>`, `<sound tempo>` | `tempo` (any part; metronome wins at the same place) |
| `<time>`, `<key>` | `meter`, `key` from the first part |
| `<dynamics>` | `dyn` levels for every voice of the part: ppp 20, pp 28, p 40, mp 56, mf 72, f 88, ff 104, fff 120 (inside the LilyPond back end's bands) |
| `<wedge>` | `dyn` ramp in sixteenth steps to the next dynamic mark (or ±16) |
| `<pedal>` start / change / stop | `pedal down` / re-pedal / `up` |

**Invariant 5.** Notes are assigned to their voice in time order; a note that
would overlap the voice's current chord (or join it with another length) goes to
the first extra voice of the same part and staff where it fits, and is counted
as a *split*.

**Not imported (phase 1), counted in the report:** grace notes, articulations,
ornaments, fermatas, arpeggios, slurs, glissandi, cue notes, text, rehearsal
marks, chord symbols, D.C. / D.S. / coda jumps, unpitched percussion. Pickup
bars are not represented (the music starts at `@0`; the preview's barlines are
shifted).

**Phase 2** turns the sounding ones into sound: staccato and friends (length,
velocity), grace notes (time taken from a neighbour), trills and turns (written
out), arpeggios (staggered onsets), fermatas (tempo dip). That is where most
overlap inside a voice is expected.

## Corpus results (21 pieces, 2026-12-11)

The prototype's 21 piano pieces all import and pass `calliope check`. They are
copied to `corpus/musicxml/`, which is git-ignored (third-party arrangements stay
local). `cargo test -p calliope-musicxml corpus` imports every file there, or in
`$CALLIOPE_MXL_CORPUS` if set; it is skipped when neither exists.

`scripts/build-corpus.sh [CORPUS_DIR] [OUT_DIR]` imports every piece and builds
`.sir`, `.ly`, `.pdf` and `.wav` into `corpus/out/` (also git-ignored), with each
importer report next to it, for comparing the previews and renders with the
original scores (about 2 minutes for the 21 pieces).

| | Count |
|---|---|
| notes imported | ≈ 41 000 (after repeats) |
| **split for invariant 5** | **45** (31 overlaps in 6 files, 14 chord notes of another length in 4 files) |
| staccato / accent / tenuto | 2 863 / 303 / 24 |
| slurs | 2 577 |
| cross-staff notes | 1 331 (Moonlight 1st and 3rd movements) |
| grace notes | 397 |
| arpeggios | 137 |
| fermatas / trills | 44 / 55 |
| `sf`, `fp`, `fz` read as levels | 158 |

So far the Score IR holds the sound of every piece; invariant 5 needed extra
voices for 45 notes. The question of relaxing it (a voice whose notes may
overlap) is decided after phase 2, with its numbers.
