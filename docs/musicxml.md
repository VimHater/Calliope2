# MusicXML importer

Status: phases 1–2 implemented · 2026-12-11 · crate: `crates/musicxml` (`calliope-musicxml`)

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

## Mapping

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

### Notations realized as sound (phase 2)

Each has one fixed interpretation, counted under *realized as sound*:

| Notation | Sound |
|---|---|
| staccato / staccatissimo / portato | the note's last tied segment sounds ½ / ¼ / ¾ of its length |
| tenuto | full length (no change) |
| accent / strong accent | velocity 100 / 110 (default 80) |
| articulation on one note of a chord | applies to the whole chord (same voice and onset) |
| grace notes (slashed, or a group) | a 32nd each, at most half the main note, taken from the **start** of the main note (and of its chord) |
| appoggiatura (one unslashed grace) | half the main note (⅔ if dotted) |
| `steal-time-following` | that share of the main note |
| trill | principal and upper neighbour alternating in 32nds (an even count, at least 2) |
| mordent / inverted mordent | principal, lower / upper neighbour (32nds, at most ¼ each), principal for the rest |
| turn / inverted turn | upper–principal–lower–principal (inverted: lower first), a quarter of the note each |
| neighbour notes | the next letter up or down, with the key signature's accidental, or the ornament's `<accidental-mark>` |
| arpeggio | marked notes starting together (across voices and staves) start 1/64 apart, bottom up (top down if marked), all ending together |
| fermata (on a note or rest) | tempo halved while it lasts, then restored; overlapping fermatas merge; one over a tempo change is left out |

**Still not imported**, counted as skipped: slurs, fingering and other
technical marks, glissandi, text, rehearsal marks, chord symbols, barline
fermatas, D.C. / D.S. / coda jumps, cue notes, unpitched percussion, grace notes
with no note after them. Pickup bars are not represented (the music starts at
`@0`; the preview's barlines are shifted).

**Splits are attributed** to where the note came from: `written`,
`grace note`, `ornament` or `arpeggio`.

## Corpus results (21 pieces, 2026-12-11)

The prototype's 21 piano pieces all import and pass `calliope check`. They are
copied to `corpus/musicxml/`, which is git-ignored (third-party arrangements stay
local). `cargo test -p calliope-musicxml corpus` imports every file there, or in
`$CALLIOPE_MXL_CORPUS` if set; it is skipped when neither exists.

`scripts/build-corpus.sh [CORPUS_DIR] [OUT_DIR]` imports every piece and builds
`.sir`, `.ly`, `.pdf` and `.wav` into `corpus/out/` (also git-ignored), with each
importer report next to it, for comparing the previews and renders with the
original scores (about 2 minutes for the 21 pieces).

After phase 2: **46 583 notes, 106 voices.**

| Moved to an extra voice (invariant 5) | Notes | Files |
|---|---|---|
| overlap from an arpeggio | 89 | 5 |
| overlap, as written | 31 | 6 |
| chord note of another length, as written | 26 | 4 |
| from grace notes or ornaments | **0** | — |
| **total** | **146 (0.3 %)** | |

| Realized as sound | Count |
|---|---|
| staccato / staccatissimo / tenuto | 2 863 / 3 / 24 |
| accent / strong accent | 303 / 2 |
| grace notes / appoggiaturas | 396 / 1 |
| trills / mordents / turns | 55 / 13 / 6 |
| arpeggios | 40 |
| fermatas | 44 |

Grace notes cause no overlap because they take time from the start of their
main note instead of sounding over it.

**Decision: invariant 5 is kept** (`scoreir.md` §4): 0.3 % of notes need an
extra voice, and the extra voice loses nothing in sound.

**Preview fixes the corpus prompted** (`targets.md` §5): a dynamic is printed
once per staff even when several voices carry it, and empty bars of a staff's
second and later voices are invisible spacers, so split-off voices do not fill
the staff with rests.
