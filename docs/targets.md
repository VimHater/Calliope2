# Targets — implementation plan

Status: phases 1–3 implemented · 2026-12-10 · depends on: [`scoreir.md`](scoreir.md)

A **target** turns a well-formed Score IR into an output. Every target reads only
the Score IR and the shared layers below (`scoreir.md` §6); none sees the Music IR or the
source program. So all targets can be built and tested **from hand-written `.sir`
files** (`docs/examples/scoreir/`) before the front end exists.

```
                      ┌─► midi      → .mid
Score IR ──► perform ─┼─► audio     → .wav / live playback ──► visualizer (window)
   │                  │
   └──────────────────┴─► lilypond  → .ly  ──(lilypond binary)──► .pdf / .svg / .png
```

---

## 1. Targets and phases

| Phase | Target | Output | Native code | Main difficulty |
|---|---|---|---|---|
| 0 | Score IR core | `.sir` | — | (prerequisite: parse, print, validate) |
| 1 ✓ | `perform` + instrument table | — (shared layer) | — | overlapping same-key notes |
| 1 ✓ | **MIDI** | `.mid` | — | channel allocation |
| 2 ✓ | **LilyPond** | `.ly` (+ `.pdf`/`.svg`/`.png` if `lilypond` is installed) | — | spelling durations into notatable values |
| 3 ✓ | **Audio** | `.wav`, playback | miniaudio (playback only) | SoundFont synthesis, timing, levels |
| 4 | **Visualizer** | window | raylib | sync to the audio playhead |
| later | MusicXML export, video export | `.musicxml`, `.mp4` | — / ffmpeg | — |

Order rationale: MIDI came first because it is the smallest target and is audible
in any player, so it checks the whole chain early. LilyPond is pure Rust but the
hardest algorithm. Audio came after the shared layers were stable; synthesis is
pure Rust (rustysynth), and the only C code is the miniaudio playback shim.

---

## 2. Code layout

```
src/
  scoreir/                 (exists) data, parse, print, validate
  analysis.rs              (exists) erase, slices
  targets/
    mod.rs                 TargetError, Target enum, dispatch by file extension
    instruments.rs         instrument table: name → GM program → SSO .sfz path
    perform.rs             TempoMap, pedal_spans, levels; Score → Performance
    notation.rs            staves, events (chords + rests), bars
    midi.rs                Performance → SMF bytes
    lilypond/
      mod.rs               Score → .ly text, run the lilypond binary
      pitch.rs             spelled pitch → LilyPond name (C4 → c', Eb4 → ees')
      rhythm.rs            durations → note values, ties, dots, tuplets
      dynamics.rs          levels() → marks and hairpins
    audio.rs               render() with rustysynth, wav(), play() via the shim
  bin/
    calliope.rs            CLI: input .sir → output picked by extension
native/
  play.c                   miniaudio playback shim: one blocking function
third_party/
  miniaudio/               miniaudio.h v0.11.26 + LICENSE (vendored)
  soundfonts/              GeneralUser GS .sf2 + LICENSE (embedded)
build.rs                   compiles native/play.c with `cc`
```

**No cargo features for audio.** Audio is always built. It needs a C compiler
for the miniaudio shim, which every machine that can link Rust already has
(gcc/clang on Linux and macOS, MSVC Build Tools on Windows). The visualizer may
get a `visual` feature (raylib) in phase 4.

**No `bindgen`.** miniaudio's structs (`ma_device_config` and friends) are large
and version-dependent, so Rust does not bind them. `native/play.c` exposes one
plain function, declared by hand in `audio.rs`:

```c
int calliope_play(const float *frames, uint64_t n_frames, uint32_t rate, int null_backend);
const char *calliope_play_error(int result);
```

---

## 3. Shared layers

### 3.1 Instrument table (`instruments.rs`)

Port of the prototype's 16-entry table (Piano … Bassoon): name, GM program,
`.sfz` path relative to the Sonatina Symphonic Orchestra (SSO) root.

```rust
pub struct InstrumentInfo { pub name: &'static str, pub gm: u8, pub sfz: &'static str }
pub fn lookup(name: &str) -> Option<&'static InstrumentInfo>;

pub fn gm_program(i: &Instrument) -> Result<Option<u8>, TargetError>;   // done (phase 1)

```

The `.sfz` paths are kept for a later sample-library renderer (SSO through
sfizz); the SoundFont renderer of phase 3 uses only `gm`.

An unknown `Named` instrument is an error here (the Score IR deliberately does not
check names). A part with no `instr` line plays `Piano` until its first one.
`perform` checks the instrument names of every declared part, even one without
voices.
`gm_program` is `None` for `drums` and for `sfz` (a custom patch has no GM number;
MIDI writes no program change for it).

### 3.2 Performance (`perform.rs`)

The Score IR is a *score*; MIDI and audio both need a *performance*: note-on/off
events per channel. `perform` builds it once.

```rust
pub fn perform(score: &Score) -> Result<Performance, TargetError>;   // validates first

pub struct Performance {
    pub groups: Vec<Group>,             // one per channel / synth, by part then lowest voice
    pub events: Vec<PerfEvent>,         // sorted by (at, kind, group); at in score time
}
pub struct Group {
    pub part: Part,
    pub name: String,                      // the part's name
    pub voices: Vec<Voice>,
    pub instruments: StepFn<Instrument>,   // the part's instrument over time
    pub levels: StepFn<u8>,                // dyn over time (same for all its voices)
    pub drums: bool,
}
pub struct PerfEvent { pub at: Time, pub group: usize, pub kind: PerfKind }
pub enum PerfKind {                     // declaration order = order at one instant
    Instrument,                         // at @0 and at each instrument change
    NoteOff { key: u8 },
    Pedal   { down: bool },             // up before down: a re-pedal
    Level   { level: u8 },              // at @0 only if not 127
    NoteOn  { key: u8, vel: u8 },
}
```

`StepFn`s are normalized (a step at `@0` becomes the initial value, a step to the
value already in force is dropped), so two are equal iff they agree at every time.

Events stay in **score time** (`Time`, whole notes). MIDI converts to ticks and
writes tempo events (MIDI has its own tempo map); audio converts to samples with
`TempoMap`. Neither re-derives anything from the Score IR.

Rules `perform` enforces, so targets don't each re-solve them:

| Situation | Handling |
|---|---|
| Note-off and note-on at the same time | off first, so repeated notes re-strike |
| Two voices of one group play the same key overlapping | reference-count per (group, key): one note-on, one note-off when the last ends; a new onset while sounding = off + on (re-strike) |
| `vel=0` | dropped (MIDI note-on velocity 0 means note-off) |
| `pitch.midi()` outside `0..=127` | `TargetError::PitchOutOfRange` naming the note |
| Re-pedal (`down` while down) | `Pedal{down:false}` then `Pedal{down:true}` at the same time |
| Pedal | per part (`pedal_spans(score, part)`); every group of the part gets it |

**Grouping.** A group is the voices of one part whose `dyn` levels agree at every
time (CC 11 is per channel, see §6.3); usually a part is one group. Two parts
never share a group, even with the same instrument (two players). A part that
is `drums` at one time and pitched at another is `TargetError::MixedDrums`.

---

## 4. MIDI (`midi.rs`) — phase 1

Pure Rust, no dependency. Standard MIDI File **format 1**:

- **Track 0 (conductor):** tempo meta (µs per quarter = `60e6 / (bpm · unit · 4)`),
  time-signature meta (`dd = log2(den)`, exact because `den` is a power of two),
  key-signature meta (`Key::fifths`, mode). This fixes the prototype, which baked
  tempo into note lengths and wrote a constant 120 bpm.
- **One track per group:** track name (the part's name), program
  change, notes, CC 64 (pedal), CC 11 (level).
- **Ticks:** 480 per quarter, `tick = round(at · 1920)`. Exact for every duration
  whose denominator divides 1920 (all of 1/64, triplets, quintuplets); others round
  to the nearest tick.
- **Channels:** melodic groups get channels 0–15 skipping 9 (0-based), in group
  order; every drum group plays on 9. More than 15 melodic groups is
  `TargetError::TooManyChannels` (sharing a channel would mix their notes and
  CC 11, so it is not attempted).
- **Event order** in a track is `perform`'s exact-time order, so a note shorter than
  half a tick still has its note-on before its note-off.
- **Limits** → `TargetError::MidiLimit`: tempo outside 1..=16777215 µs per quarter,
  meter numerator above 255, a gap over 2^28 − 1 ticks. A key with more than 7
  sharps or flats (`Key::fifths() == None`) gets no key-signature meta.

```rust
pub struct MidiOptions { pub ticks_per_quarter: u16 }      // default 480
pub fn write(score: &Score, opts: &MidiOptions) -> Result<Vec<u8>, TargetError>;
```

**Tests.** Golden bytes for 2–3 tiny scores. For every example: a small SMF reader
(test-only, ~80 lines) reads the bytes back; the (onset, key, duration) set must
equal `analysis::erase(score)` after tick rounding.

---

## 5. LilyPond (`lilypond/`) — phase 2

**Role (decided 2026-12-10): a preview of what sounds.** This back end reads
only the Score IR, which holds sound, not notation (`scoreir.md` §3). Pieces
whose source uses staccato, grace notes, slurs, 8va or repeats come out with
those lowered to their sound (a staccato quarter prints as a sixteenth and a
rest). A faithful score will be engraved from the Music IR, which keeps the
notation; that back end reuses `notation.rs` and the rhythm, pitch and dynamics
code here. Until then this output is a check of the sound, and the place where
rhythm spelling is developed.

Produces `.ly` text. If the `lilypond` program is on `PATH`, the CLI can also run
it to get `.pdf`/`.svg`/`.png` (official builds exist for Linux, macOS, Windows);
otherwise it writes the `.ly` and says so.

```rust
pub struct LyOptions { pub title: Option<String> }
pub fn write(score: &Score, opts: &LyOptions) -> Result<String, TargetError>;
// Runs `lilypond` (or $CALLIOPE_LILYPOND); returns the file(s) written:
// `output`, or one per page for multi-page SVG/PNG.
pub fn render(ly: &str, output: &Path, format: LyFormat) -> Result<Vec<PathBuf>, TargetError>;
```

Status: done (`src/targets/lilypond/`). Output targets LilyPond 2.24+ (tested
with 2.26). Tempo, meter and key changes live in a `global` block of skips
(`s1*n/d`) included in every staff; a bar cut short by a meter change gets
`\set Timing.measureLength`. Every note carries its duration. A tempo unit
with no single symbol (e.g. `1/12`) is converted to quarter notes.

### 5.1 Structure

- `notation` (done) gives the layout: `parts()` (parts in part-number order, each
  with its staves; voices of a part with the same staff name share a staff; a
  voice declared without a staff name gets its own; staves ordered by lowest
  voice; parts without voices are skipped), `events(v)`
  (chords by onset, gaps as rests, from `@0` to the voice's last note), `bars()`
  (from `@0` until the music ends; a mid-bar meter change cuts the bar short; the
  last bar keeps its full length).
- A part with one staff: `\new Staff \with { instrumentName = "<part>" }`. A part
  with two or more staves: `\new PianoStaff \with { instrumentName = "<part>" }`
  around plain `\new Staff`s (brace, one name, shared barlines). Staff names are
  not written (they are local to a part, so they could clash as LilyPond ids).
- Voices on a staff become `\new Voice` with `\voiceOne`, `\voiceTwo`, … (stems
  up/down).
- A `drums` part: `\new DrumStaff \drummode { … }` with names from a GM key table
  (`36 → bassdrum`, `38 → acousticsnare`, `42 → closedhihat`, …).
- **Clef** is not in the IR: pick treble if the staff's median pitch ≥ `C4`, else
  bass.
- Global `tempo` / `meter` / `key` lines → `\tempo 4 = 120`, `\time 3/4`,
  `\key ees \major` at their onsets, emitted in every staff.

### 5.2 Pitch (`pitch.rs`)

Absolute mode, Dutch names (LilyPond's default): `C4 → c'`, `Eb4 → ees'`,
`F#3 → fis`, `Bbb2 → beses,`. Spelling comes straight from the IR, so no
enharmonic guessing.

### 5.3 Rhythm (`rhythm.rs`) — the hard part

**The problem.** The IR stores any rational duration at any onset (`5/8`,
`1/12`, …). Printed music only has fixed symbols:

| Symbol | Length (whole notes) |
|---|---|
| whole … 64th | 1, 1/2, 1/4, 1/8, 1/16, 1/32, 1/64 |
| dot / double dot | adds half / half + quarter: dotted quarter = 3/8, double-dotted quarter = 7/16 |
| tie `~` | joins symbols into one sound: half tied to eighth = 5/8 |
| tuplet bracket | squeezes notes: `\tuplet 3/2` = 3 eighths in the time of 2, each 1/12 |

`notation::events(v)` gives each voice as chords and rests. Three steps turn them into
symbols, in this order.

**Beats.** From the meter in force: simple meters (`2/4`, `3/4`, `4/4`, …) have a
beat of `1/den`; compound meters (`6/8`, `9/8`, `12/8`: `num` divisible by 3,
`num > 3`, `den ≥ 8`) have a beat of `3/den` (a dotted quarter in `6/8`).

#### Step 1: cut at barlines

A note cannot cross a barline in print. Using `notation::bars()`, an event crossing a
barline is cut in two: tied (`~`) for notes, two separate rests for rests.

```
4/4, IR:  @3/4  1/2  1  B5          ; ends @5/4, bar 2 starts @1
print:    b''4~ | b''4
```

#### Step 2: tuplets

A duration whose denominator has an odd factor `q > 1` (`1/12 = 1/(4·3)`: `q = 3`;
`1/20`: `q = 5`) cannot be written with plain symbols. Such events are wrapped in a
tuplet bracket `\tuplet q/p { … }`, `p` = largest power of two `< q`, and their
durations are scaled by `q/p` so they become plain values.

**Finding the bracket span.** Start with the smallest beat-aligned span around
the event: from the beat at or before its start to the beat at or after its end.
If that does not work, move the end one beat later, up to the bar end; then move
the start one beat earlier and try the ends again. Take the first span that
works, so the bracket covers only the tuplet and plain notes around it stay
outside.

A span *works* when no event crosses its start or end, and after scaling by `q/p`
every event inside is a sum of powers of two. All events in the span go inside the
bracket.

```
IR:     @0     1/12  1  E5           ; three notes filling beat 1
        @1/12  1/12  1  F#5
        @1/6   1/12  1  G5
span:   beat 1 works; q = 3, p = 2; 1/12 · 3/2 = 1/8
print:  \tuplet 3/2 { e''8 fis'' g'' }
```

Half-note triplets in `4/4` (three notes of `1/6`) on beat 1: the first note
gives the span `@0 → @1/4`, which the second note `@1/6 → @1/3` crosses. Moving
the end to `@1/2` works: `1/6 · 3/2 = 1/4`, so `\tuplet 3/2 { c'4 d' e' }`. The
same triplet on beats 2–3 after a quarter gets the span `@1/4 → @3/4`, so the
quarter stays outside: `c'4 \tuplet 3/2 { d'4 e' f' } g'4`.

Quintuplets work the same way: five notes of `1/20` in one beat → `q = 5`, `p = 4`,
`1/20 · 5/4 = 1/16` → `\tuplet 5/4 { …16 }`.

**Bars that cannot be written exactly** (different odd factors in one span,
such as a triplet nested in a quintuplet, or lengths such as `13/384` that
realized ornaments or generated music produce) are rounded: every note
boundary and mark time inside that bar snaps to the nearest 64th from the
bar's start (`rhythm::quantize_bar`), and `write_with_warnings` returns a
warning naming the voice and bar (`calliope build` prints it). Other bars stay
exact. Only a bar that still cannot be written after rounding is
`TargetError::Unnotatable`. The Score IR allows any length, so the preview must
not fail on one. A tuplet crossing a barline is cut
and tied like any note; each bar then usually gets a bar-wide bracket. Notes
shorter than a 128th are also `Unnotatable`, as are drum keys outside 35..81.

#### Step 3: split into symbols

After step 2 every duration is a sum of powers of two. Each one is written with as
few symbols as possible, by two rules:

1. **Largest symbol that fits**, with up to two dots: `3/8 → 4.`, `7/16 → 4..`,
   `5/8 → 2~8`.
2. **Keep beats visible:** outside tuplet brackets, a note may cross a beat
   boundary only if it starts on a beat; otherwise it is split at the beat and
   tied.

```
4/4, IR:  @0    3/8  1  A4           ; starts on a beat        → a'4.
          @1/8  1/4  1  A4           ; off the beat, crosses @1/4 → a'8~ a'8 (not a'4)
```

Rule 2 is a style choice (some editors print the off-beat quarter as one symbol);
it lives in one function so it can change.

**Rests** follow their own rules, so the beats stay visible:

1. A bar with no notes is one bar rest `R` (`R1`, `R2.`, `R1*5/8`), centred.
   In every voice but a staff's first it is an invisible spacer (`s1`), so a
   voice that plays only now and then (for example one split off to keep
   `scoreir.md` invariant 5) does not fill the staff with rests.
2. A rest that starts off the beat first fills up to the next beat with plain
   values, smallest first: `r16 r8` (not `r8.`).
3. Then whole beats, in groups of 2, 4, … beats that start on a multiple of the
   group size: in `4/4` a half rest only on beats 1 or 3, so beats 2–4 are
   `r4 r2` and beats 2–3 are `r4 r4`.
4. Then what is left of the last beat, from the beat's start: `r8 r16`.

A rest is first cut where a dynamic or pedal mark falls inside it, so the
mark gets its own symbol: a pedal change on beat 4 of an empty `4/4` bar gives
`r2 r4 r4\sustainOn`, not a bar rest with the mark pushed to the next note.

Rests are never dotted, except one beat of a compound meter (`r4.` in `6/8`) or
a group of those (`r2.` for two beats of `12/8`). Rests inside tuplet brackets
use rule 1 of the note rules.

```
4/4:  c'4 r2.    →  c'4 r4 r2
      c'4 r2 c'4 →  c'4 r4 r4 c'4
```

#### Worked example

IR, `4/4`, one voice:

```
@0     1/12  1  E5
@1/12  1/12  1  F#5
@1/6   1/12  1  G5
@1/4   3/8   1  A5        ; beat 2
                          ; gap @5/8 → @3/4 = rest 1/8
@3/4   1/2   1  B5        ; crosses the barline
```

1. Barline: B5 → `1/4` tied to `1/4` in bar 2.
2. Tuplet: beat 1 holds `1/12`s → `\tuplet 3/2 { e''8 fis'' g'' }`.
3. Symbols: A5 `3/8` on a beat → `a''4.`; gap → `r8`; B5 → `b''4~ | b''4`;
   padding after it → `r4 r2` (a half rest on beat 3, not `r2.`).

```lilypond
\tuplet 3/2 { e''8 fis'' g'' } a''4. r8 b''4~ | b''4 r4 r2
```

Bar 1 sums to `1/4 + 3/8 + 1/8 + 1/4 = 1`.

#### Why this is in the back end

The IR keeps the *sound* ("B5 lasts 1/2 from @3/4"); ties, dots and brackets are
how one target *draws* it, and MIDI and audio do not care. Steps 1–3 are pure
functions over `(onset, duration)` lists, unit-tested without LilyPond installed.

### 5.4 Dynamics and pedal

- `perform::levels(v)`: an isolated level → mark by table (`≤ 31 pp`, `≤ 47 p`,
  `≤ 63 mp`, `≤ 79 mf`, `≤ 95 f`, `> 95 ff`); a run of ≥ 3 strictly rising
  (falling) levels, each at most one bar after the previous, → `\<` (`\>`)
  from its first to its last step, mark at the end. The one-bar limit keeps a
  level held for several bars out of the hairpin: 60 at bar 1 then 70, 85, 100
  at bars 5–7 prints `mp`, then `mf \<` from bar 5 to `ff`.
- `perform::pedal_spans(part)` → `\sustainOn` / `\sustainOff`, printed once per
  part, on the first voice of its lowest staff.

- Dynamics are printed only for voices with `dyn` lines; a mark that repeats
  the previous one is dropped, and a mark already printed at the same time by
  an earlier voice of the same staff is not printed again (a part's voices
  usually share its dynamics). Marks attach to the first note or rest starting
  at or after their time; a mark at the very end uses `<>` (e.g. the final
  `\sustainOff`).

**Tests.** Golden `.ly` per example in `tests/golden/lilypond/` (regenerate with
`CALLIOPE_BLESS=1 cargo test --test targets_lilypond`, then review the diff).
An integration test runs `lilypond` on each golden file and fails on any error
or warning (bar checks included); it is skipped when `lilypond` is not
installed. Rhythm steps 1–3 have unit tests in `rhythm.rs`.

---

## 6. Audio (`audio.rs`) — phase 3

### 6.1 Pipeline

```
Performance ──► rustysynth (one synth, 16 MIDI channels) ──► f32 stereo (Pcm)
                                                              ├─► wav()  → 16-bit PCM .wav
                                                              └─► play() → native/play.c → miniaudio device
```

```rust
pub static GENERAL_USER_GS: &[u8];                 // the embedded .sf2
pub struct Pcm { pub sample_rate: u32, pub frames: Vec<[f32; 2]> }
pub struct Rendered { pub pcm: Pcm, pub warnings: Vec<String> }
pub fn load_soundfont(bytes: &[u8]) -> Result<Arc<SoundFont>, TargetError>;
pub fn render(score: &Score, font: &Arc<SoundFont>, sample_rate: u32) -> Result<Rendered, TargetError>;
pub fn wav(pcm: &Pcm) -> Result<Vec<u8>, TargetError>;
pub fn play(pcm: &Pcm, from_frame: usize, device: Device) -> Result<(), TargetError>;
```

### 6.2 Synth

**rustysynth** (pure Rust port of MeltySynth, MIT, no dependencies) plays the
SoundFont. One synthesizer renders the whole score on the same channels as MIDI
(`midi::channels`: melodic groups on 0–15 skipping 9, drums on 9 with bank 128):

| `PerfKind` | Synth call |
|---|---|
| `Instrument` | program change to `gm_program`; `drums` sends nothing (channel 9 is the kit) |
| `NoteOn` / `NoteOff` | `note_on` / `note_off` |
| `Pedal` | CC 64 (127 / 0) |
| `Level` | CC 11 (expression), so `dyn` affects sounding notes too |

An `sfz "…"` instrument has no SoundFont preset: it plays as Piano (program 0)
with a warning. Sample libraries (SSO through sfizz) are a later addition.

**Timing.** Event times go through `TempoMap::seconds` to frames,
`round(seconds · rate)`. The synth renders in blocks of 32 frames and applies an
event at the next block, so an event can sound up to 0.7 ms late at 48 kHz.

**Tail.** After the score's end, rendering continues until a 0.1 s stretch is
below −80 dBFS, at most 10 s, so releases and reverb are not cut off.

**Polyphony** is 256 voices (rustysynth's default of 64 is too few for a pedalled
piano).

### 6.3 Level

A fixed master gain (rustysynth master volume 2.0, i.e. +12 dB over its
default): a single `vel=80` piano note peaks around −14 dBFS, the examples peak
between −13 and −3 dBFS. The gain is fixed rather than normalized per piece, so a
`pp` piece stays quieter than an `ff` one. If a mix would still clip, the whole
render is scaled to a −0.2 dBFS peak and a warning says by how much.

### 6.4 Output

**WAV:** 16-bit PCM stereo, written in Rust (44-byte header, no library).
Samples are clamped to ±1. More than 4 GiB of data (about 6 hours at 48 kHz) is
an error.

**Playback:** the whole piece is rendered first, then `native/play.c` plays the
buffer and blocks until it has finished. The device callback only copies frames,
so playback cannot stutter on slow synthesis. miniaudio picks the system's
default output (WASAPI, CoreAudio, PipeWire/PulseAudio/ALSA) and loads that
backend at run time, so building needs no audio headers. The shim is compiled
with only playback (`MA_NO_DECODING`, `MA_NO_ENGINE`, …). `play --from TIME`
starts at that score time.

Rendering first costs a short wait before sound starts (about 0.2 s for the
examples in a debug build). If long pieces make that wait noticeable, render on
a thread into a growing buffer and let the callback follow it.

### 6.5 Native build (`build.rs`)

Source files use no relative paths: `build.rs` resolves every path from
`CARGO_MANIFEST_DIR` and hands it to the compilers. `cc` compiles
`native/play.c` with `third_party/miniaudio/` on the include path, so the shim
does `#include "miniaudio.h"` (with `MINIAUDIO_IMPLEMENTATION`); it builds at
`-O2` even in debug builds, with warnings off for the vendored code. For Rust,
`build.rs` sets `CALLIOPE_DEFAULT_SF2` to the SoundFont's absolute path, read
by `include_bytes!(env!("CALLIOPE_DEFAULT_SF2"))`. Links `pthread`, `m`, `dl` on Linux and the BSDs, and
the CoreFoundation, CoreAudio and AudioToolbox frameworks on macOS; Windows
needs nothing extra. Debug builds compile rustysynth at `opt-level = 3`
(`[profile.dev.package.rustysynth]`), otherwise rendering is ~30× slower.

**miniaudio pin:** v0.11.26, commit `877ea4a7c2601c7b0f2a44e83dfac42e6470fea6`,
`miniaudio.h` sha256 `6b376c7f…5e45cb6c30b97ef0f3c9c3e0e`. License: public domain
or MIT-0, at the reader's choice (`third_party/miniaudio/LICENSE`).

### 6.6 Sound files

The built-in **GeneralUser GS** (§10.3) is embedded with `include_bytes!` and
parsed at each render (about 0.1 s), so audio works with no setup. `--sf2 FILE`
uses another SoundFont 2 file instead.

**Tests** (`tests/targets_audio.rs`, `tests/cli.rs`): every example renders
(length ≥ the score, tail capped, finite samples, peak in range); silence before
the first onset and sound within 20 ms after it; the tail ends in silence; `dyn`
lowers the level; drums and program changes sound; renders are deterministic;
`sfz` falls back with a warning; `build -o x.wav` equals `audio::wav`; `play`
runs on miniaudio's null device (`CALLIOPE_NULL_AUDIO=1`, real time, silent).
No golden audio files.

---

## 7. Visualizer — phase 4, feature `visual`

Separate binary (`src/bin/calliopev.rs`), raylib via hand-written bindings (plain
C structs). Reads `notation::parts()` for lanes, `Score::voices()` for notes,
`TempoMap` for x-positions, and a playhead, which needs `audio::play` to report
its position (today it blocks until the end). Port the prototype's two modes (DAW
lanes, falling-notes piano) and transport keys. Not planned in detail yet.

---

## 8. CLI (`src/bin/calliope.rs`, logic in `src/cli.rs`)

clap (derive), four subcommands. Until the front end exists, input is a `.sir`
file. `FILE` / `OUT` may be `-` for stdin / stdout, so a generator can pipe in:
`gen | calliope build - -o out.mid`.

```
calliope check FILE...                 check each file against the §4 rules
calliope fmt [--check] FILE...         rewrite each file in canonical form (in place)
calliope build FILE -o OUT [options]   convert; target picked by OUT's extension
calliope play FILE [options]           render, then play on the default device
```

**`check`** parses and validates every file, printing each problem rustc-style
(`file:line: error[5]: overlap in voice 1: D4 sounds until @5/4`; whole-file
problems have no line; parse errors are `file:line:col: error: …`).

**`fmt`** parses, sorts into canonical order, prints canonically and writes back
only if the text changed. Comments and blank lines are dropped (the format is
mostly generated). It does not validate; a file that does not parse is reported
and left untouched. `--check` writes nothing, prints the names of files that
would change, exits 1 if any. `fmt -` reads stdin and writes stdout.

**`build`** validates first (same output as `check`, nothing written on failure),
then writes via `OUT.tmp` + rename so a failure never leaves a partial file.

| `-o` extension / `--format` | Target | Status |
|---|---|---|
| `.sir` / `sir` | canonical print | done |
| `.mid`, `.midi` / `mid` | MIDI | done |
| `.ly` / `ly` | LilyPond text | done |
| `.pdf` `.svg` `.png` | LilyPond text, then the `lilypond` program; without it, writes `OUT.ly` and exits 2 | done |
| `.wav` / `wav` | audio render (16-bit PCM stereo) | done |

| Flag | Meaning |
|---|---|
| `-o, --output OUT` | required; `-` = stdout, then `--format` is required |
| `--format F` | overrides the extension |
| `--tpq N` | MIDI ticks per quarter, `1..=32767`, default 480 |
| `--title TEXT` | title above the score (LilyPond outputs) |
| `--sf2 FILE` | SoundFont 2 file instead of the built-in GeneralUser GS (audio) |
| `--rate HZ` | sample rate, `16000..=192000`, default 48000 (audio) |

**`play`** takes `--sf2`, `--rate` and `--from TIME` (`@3/2`, `3/2` or `2`, in
whole notes; after the score's end is a usage error). Audio warnings (an `sfz`
instrument played as Piano, a mix scaled down) go to stderr as
`file: warning: …` and do not change the exit code. A bad SoundFont or no audio
device is exit 2.

**Exit codes:** 0 success; 1 bad input (parse error, rule violation, target error
such as an unknown instrument); 2 usage error, I/O error or a format not
implemented yet. Silent on success.

**Tests** (`tests/cli.rs`) run the binary: exit codes, `check` output against the
`ERROR [n]` comments of `90_invalid.sir`, `fmt` in place / `--check` / stdin,
`build` bytes equal to `midi::write`, stdin/stdout piping.

---

## 9. Errors

```rust
pub enum TargetError {
    Invalid(Vec<Violation>),              // score not well-formed
    UnknownInstrument(String),
    PitchOutOfRange { at: Time, voice: Voice, pitch: Pitch },
    MixedDrums { part: Part },            // drums at one time, pitched at another
    TooManyChannels(usize),
    MidiLimit(String),                    // tempo, meter or time SMF cannot hold
    Unnotatable { at: Time, voice: Voice, reason: String },
    LilypondNotFound,
    Lilypond { status: Option<i32>, stderr: String },   // None: killed by a signal
    Audio(String),                        // bad SoundFont, sample rate, audio device
    Io(String),                           // message; keeps TargetError: PartialEq
}
```

---

## 10. Open decisions

1. **Piano grand staff.** Decided: the IR gets parts (`scoreir.md` §2.2
   **Parts, voices and staves**, rule 8, §12.5): `part` and `voice` lines replace
   `staff`, and `instr` and `pedal` move from voice to part. A part with two or
   more staves prints as one braced system (`\new PianoStaff \with {
   instrumentName = "<part>" }`), with pedal marks once under its lowest staff.
   `perform` groups by part (split further only by differing `dyn` levels), so
   the pedal-span merging and "identical spans" rules are gone. Implemented.
2. **Windows.** Decided: no Unix-only APIs or libraries anywhere (no
   `std::os::unix`, no POSIX-only C calls in the shim; paths via `std::path`).
   Builds and CI target Linux for now; Windows (MSVC) builds are next. The
   audio code was chosen for this: rustysynth is pure Rust and miniaudio
   supports WASAPI and needs no import libraries.
3. **Built-in soundfont.** Decided: embed **GeneralUser GS** by S. Christian
   Collins (full GM bank 0 + variation banks, 13 drum kits; 32.3 MB).
   - **Pinned file:** `GeneralUser-GS.sf2` from
     `github.com/mrbumpy409/GeneralUser-GS` at commit `9704918364` (v2.0.3; the
     file's own name field says "2.0.3 BETA"), sha256
     `9575028c…52688cfe`. The repo has no tagged releases, so the commit and hash
     are the pin (not checked at build time).
   - **Where:** `third_party/soundfonts/GeneralUser-GS.sf2` and
     `GeneralUser-GS.LICENSE.txt` (upstream `documentation/LICENSE.txt`),
     committed directly to git (no LFS).
   - **License (v2.0):** "You may use GeneralUser GS without restriction for your
     own music creation, private or commercial", and "feel free to use it in your
     software projects, and to modify the SoundFont bank". No attribution
     required; we credit it here and in the license file next to it. Modifying or
     converting (e.g. to SF3) is allowed.
   - **Caveat:** the author cannot be fully sure of every sample's origin (personal
     project since 2000, no complaints since). Accepted.
   - **Cost:** the binary grows by ~32 MB; the data is only paged in when audio
     is used.
   - **Rejected:** Vintage Dreams Waves v2.0 (307 KB, but 1996 synth-wave sound,
     and its license forbids altering or converting it).
