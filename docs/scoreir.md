# Score IR — design

Status: draft v0 · 2026-11-27 · implementation language: Rust

The Score IR is the **low-level** representation of the pipeline:

```
source → AST → typed AST → Music IR → [lower] → Score IR → MIDI / audio / LilyPond / visualizer
```

It is a **flat, time-sorted list of lines**. Every back end reads it; nothing in it
is specific to one back end. It has a text syntax (`.sir`) so it can be dumped,
diffed, hand-written for tests, and read back.

Example files: [`examples/scoreir/`](examples/scoreir/).

Design rule: **keep only what a back end cannot recover.** Anything that can be
derived (rests, bars, ties, tuplets, seconds, MIDI ticks) is *not* stored.

---

## 1. A first example

Four bars, two voices. Bars 1–3 in 4/4, bar 4 in 3/4.

```
@0     tempo 1/4 = 100
@0     meter 4/4
@0     key C major
@0     part 1 "Piano"
@0     voice 1 1 "rightHand"
@0     voice 2 1 "leftHand"
@0     instr 1 Piano

; ---- bar 1 ----
@0     1/4  1  C4
@0     1    2  C3
@1/4   1/4  1  D4
@1/2   1/2  1  E4
; ---- bar 2 ----
@1     1/4  1  F4   vel=96
@1     1    2  G2
@5/4   1/4  1  E4
@3/2   1/2  1  D4
; ---- bar 3 ----
@2     1/4  1  E4
@2     1/2  2  C3
@5/2   1/2  1  G4
@5/2   1/2  2  G2
; ---- bar 4 ----
@3     meter 3/4
@3     3/4  1  C5
@3     3/4  2  C3
@3     3/4  2  G3
```

### How to read a line

```
@1/4   1/4  1  D4
 │      │   │  └── pitch: D in octave 4 (C4 = middle C)
 │      │   └───── voice number
 │      └───────── duration, in whole notes (1/4 = quarter note)
 └──────────────── onset: time from the start of the piece, in whole notes
```

`@` means **"at"**. It is *elapsed time*, not a beat number: beat 1 of bar 1 is
`@0` because no time has passed yet. In 4/4, beat *b* of bar *n* is
`@(n−1) + (b−1)/4`; bar 2 starts at `@1`.

Comments (`; …`) are ignored. The `---- bar n ----` comments above are for humans;
the IR has no bars.

---

## 2. Line kinds

There are exactly two kinds of line. Both start with an onset.

### 2.1 Note

```
@<onset>  <dur>  <voice>  <pitch>  [vel=<0..127>]
```

| Field | Meaning |
|---|---|
| onset | when the note starts (whole notes from the start, ≥ 0) |
| dur | how long it lasts (whole notes, > 0) |
| voice | positive integer; one voice = one melodic line |
| pitch | spelled pitch: letter, accidentals, octave — `C4`, `Eb4`, `F#3`, `Bbb2`, `C-1` |
| vel | optional loudness, default `80` |

### 2.2 Control

A control line changes a setting **from its onset onwards**, until the next control
line of the same kind replaces it.

| Line | Meaning | Example |
|---|---|---|
| `tempo <unit> = <bpm>` | `bpm` beats of length `unit` per minute | `@0 tempo 1/4 = 120` |
| `meter <n>/<d>` | time signature; `d` is a power of two (1, 2, 4, …, 64) | `@3 meter 3/4` |
| `key <tonic> major\|minor` | key signature | `@0 key Eb major` |
| `part <part> "<name>"` | declares a part (one player) and its printed name | `@0 part 1 "Piano"` |
| `voice <voice> <part> ["<staff>"]` | declares a voice: its part, and the staff it is printed on | `@0 voice 3 1 "rightHand"` |
| `instr <part> <instrument>` | which instrument the part plays from here on | `@0 instr 1 Piano` |
| `pedal <part> down\|up` | the part's sustain pedal pressed / released | `@1/2 pedal 1 down` |
| `dyn <voice> <0..127>` | loudness level of the voice from here on | `@1 dyn 2 100` |

Instrument forms (the three cases of the old C++ `Control` node, plus drums);
the number is the **part**:

```
@0  instr 1 Piano               ; named instrument from the instrument table
@0  instr 2 gm 40               ; raw General MIDI program number
@0  instr 3 sfz "strings.sfz"   ; custom SFZ file
@0  instr 4 drums               ; percussion: pitch = General MIDI drum key
```

`tempo`, `meter` and `key` are **global**. `part`, `instr` and `pedal` are per
part; `voice` and `dyn` are per voice. A piece must have one `tempo`, one `meter`
and one `key` at `@0`; a part with no `instr` uses the back end's default
instrument. Part and voice numbers are separate: `instr 1` is part 1, `dyn 1`
is voice 1.

**Meter denominators** are powers of two because that is all MIDI and standard
notation can write (`4/4`, `6/8`, `3/2`; not `3/5`). The parser rejects others.

**Parts, voices and staves.** Hierarchy: **part ⊃ staff ⊃ voice**.

- A **part** is the music of one player: a piano, a violin, a drum kit.
  `part p "name"` declares it; the name is what the score prints as the
  instrument name (`"Piano"`, `"Violin I"`). Part names are distinct, so two
  pianos are `"Piano I"` and `"Piano II"`.
- A **voice** is one melodic line (§2.1, rule 5). `voice v p "staff"` declares
  it: voice `v` belongs to part `p` and is printed on the staff named `"staff"`
  of that part. Every voice that has notes or `dyn` lines is declared.
- A **staff** exists only through `voice` lines: voices of one part with the
  same staff name share a staff. Staff names are local to their part, so a staff
  can never mix two players. A `voice` line without a staff name gives the voice
  a staff of its own. Staff names are not printed.
- A part with two or more staves is printed as one braced system with one name
  (a piano grand staff).
- What belongs to the player is per part: the instrument (`instr`) and the
  sustain pedal (`pedal`). Loudness stays per voice (`dyn`), so a melody can be
  balanced above its accompaniment within one part.
- `part` and `voice` lines appear only at `@0`: voices do not change part or
  staff mid-piece. `instr` may change at any onset (a flautist switching to
  piccolo).

```
@0  part  1 "Piano"
@0  voice 1 1 "rightHand"    ; right hand, upper line
@0  voice 2 1 "leftHand"
@0  voice 3 1 "rightHand"    ; right hand, lower line
@0  instr 1 Piano
```

Notation back ends (LilyPond, the visualizer's lanes) read staves; MIDI and audio
ignore them. See §12 for why lowering, not the back end, decides all of this.

**Pedal.** A pedal belongs to a part (one player, one pedal). Each part starts
with the pedal up. `down` presses it; while it is down, every note of the part
keeps sounding after its duration ends, until `up`. A `down` while
the pedal is already down is a **re-pedal** (lift and press at the same instant),
the usual way to clear the sound at a chord change. `up` while already up is an
error. A pedal still down at the end of the piece is released at the end.
MIDI sends it as CC 64 on the part's channel(s); LilyPond prints one row of
pedal marks under the part's lowest staff.

**Dynamics.** `dyn` sets a level that applies to everything the voice plays from
that onset on, **including notes already sounding** (unlike `vel`, which is fixed
when a note starts). Default `127` (no attenuation). A crescendo is a series of
`dyn` lines; lowering samples a smooth ramp, e.g. once per sixteenth note.
Audio back ends scale a voice's output by `dyn / 127`; the notation back end
prints a mark (`pp` … `ff`) for an isolated level and a hairpin for a run of
rising or falling levels. A voice with no `dyn` line prints no dynamics.

**Drums.** In a voice of a `drums` part the pitch is only a key number: `C2` (36) is a
bass drum, `D2` (38) a snare, `F#2` (42) a closed hi-hat, per the General MIDI
percussion map. Canonical spelling uses naturals and sharps. MIDI puts every
drum voice on channel 10; LilyPond prints drum voices on a drum staff with the
matching drum names (`bd`, `sn`, `hh`).

---

## 3. What is *not* in the IR, and where it comes from

| Concept | Not stored because… | Recovered by |
|---|---|---|
| Rest | a gap in a voice *is* a rest | LilyPond back end fills gaps with `r` |
| Chord | several notes, same onset, same voice | back ends group by (onset, voice) |
| Barline | follows from `meter` lines | `bars()` in `targets::notation` (§6) |
| Tie across barline | a note is one logical event | LilyPond back end splits at barlines |
| Tuplet | `1/12` is already a triplet eighth | LilyPond back end infers `\tuplet` from denominators |
| Seconds | follow from `tempo` lines | `seconds()` in `targets::perform` (§6) |
| MIDI ticks / samples | back-end units | MIDI / audio back ends |
| Source location | diagnostics come from type checker & Music IR | — |

**Notation lives above this IR (decided 2026-12-10).** The Score IR describes
what *sounds*. Notation-only information — articulation marks, slurs, grace-note
heads, clefs, 8va lines, repeat signs, pickup bars, cross-staff placement — is
represented in the higher level (source and Music IR), which lowers each to its
sound: staccato → a shorter note, a grace note → a short note taking time from
its neighbour, a trill → its notes, 8va → the real pitches, a repeat → the music
written out, a fermata → a tempo dip. A faithful score is engraved from the
Music IR (`targets.md` §5); LilyPond output made from the Score IR is a
*preview* of what sounds. The test of this IR is therefore that every piece's
sound can be written in it (checked against real scores by the MusicXML
importer), not that every notation feature has a line.

---

## 4. Invariants

A `.sir` file is **well-formed** when:

1. **Sorted.** Lines are in non-decreasing onset order.
2. **Canonical order at equal onset.** Controls first (`tempo`, `meter`, `key`,
   then `part`, `voice`, `instr`, `pedal`, `dyn`, each kind by its part or voice
   number), then notes by voice, then by pitch (low → high).
3. **Positive durations.** Every note `dur > 0`.
4. **One control per slot.** Exactly one `tempo`, `meter`, `key` at `@0`; at
   most one global control of each kind per onset, and at most one per-part or
   per-voice control of each kind per part or voice per onset. `part` and
   `voice` only at `@0`.
5. **Voices are chord sequences.** Within one voice:
   - notes with the same onset form a chord and must have the **same duration**
     and **distinct pitches**;
   - the next onset in that voice is **≥ the end of the previous chord**
     (no overlapping notes inside a voice).
6. **Levels.** `vel` and `dyn` in `0..=127`; `gm` program in `0..=127`.
7. **Pedal state.** Per part, `up` only while the pedal is down.
8. **Declared.** Every voice used by a note or `dyn` line has a `voice` line;
   every part used by a `voice`, `instr` or `pedal` line has a `part` line; part
   names are distinct.

Rule 5 is what makes a voice printable as a single LilyPond voice and checkable
for counterpoint (one pitch, or one chord, per voice at any time). Music IR
lowering guarantees it by the voice-splitting rule of §12.

**Rule 5 is kept (decided 2026-12-11, measured on real music).** Importing 21
piano pieces (`musicxml.md`), with grace notes, ornaments and arpeggios realized
as sound, needed an extra voice for 146 of 46 583 notes (0.3 %): 89 from
arpeggios (a rolled chord's notes overlap), 57 written overlaps or chord notes
of another length, none from grace notes or ornaments. Overlap inside a line is
written as an extra voice of the same part and staff, which loses nothing in
sound; consumers keep the simple one-chord-at-a-time model.

Numbers are printed **canonically**: rationals reduced (`2/4` → `1/2`), integers
without `/1`. So `parse(print(s)) == s` and `print(parse(t)) == t` for canonical
`t`, which makes golden tests a plain text diff.

---

## 5. Grammar

```
file     ::= line*
line     ::= time ( note | control ) comment? NEWLINE
           | comment? NEWLINE

note     ::= rat  nat  pitch  ( 'vel=' nat )?
control  ::= 'tempo' rat '=' nat
           | 'meter' nat '/' pow2
           | 'key'   pclass ( 'major' | 'minor' )
           | 'part'  nat STRING          ; part, name
           | 'voice' nat nat STRING?     ; voice, part, staff
           | 'instr' nat instrument      ; part
           | 'pedal' nat ( 'down' | 'up' )   ; part
           | 'dyn'   nat nat             ; voice, level 0..127
instrument ::= IDENT                 ; Piano, Violin, … (instrument table)
           | 'gm'  nat               ; 0..127
           | 'sfz' STRING
           | 'drums'
pow2     ::= '1' | '2' | '4' | '8' | '16' | '32' | '64'

time     ::= '@' rat
rat      ::= nat ( '/' nat )?        ; den > 0
pitch    ::= pclass octave
pclass   ::= [A-G] ( '#'{1,2} | 'b'{1,2} )?
octave   ::= '-'? DIGIT+
comment  ::= ';' <anything to end of line>
```

Letters are uppercase and flats are lowercase `b`, so `Bb4` is unambiguous.
Tokens are separated by spaces or tabs; alignment is cosmetic.

---

## 6. Derived information (computed by consumers, never stored)

The IR module holds only data and its rules: the types, `parse`, `print`,
`validate`, and the accessors the rules need (`Note::end`, `Line::at`,
`Score::notes`, `Score::voices`, `Score::end`, `Score::sort_canonical`).

Everything else a consumer wants (seconds, bars, rests, pedal spans, ...) is an
*interpretation* of the score and lives with the code that interprets it. Such
functions make choices (where rests are cut, how a re-pedal maps to spans) that
can change without changing the format.

| Function | Returns | Lives in |
|---|---|---|
| `Score::voices()` | notes grouped per voice, in onset order | IR (`scoreir`) |
| `TempoMap`, `seconds(&s, t)` | score time → seconds via the `tempo` lines | `targets::perform` |
| `pedal_spans(&s, p)` | per part: `[(down_at, up_at)]` | `targets::perform` |
| `levels(&s, v)` | per voice: `dyn` step function, default 127 | `targets::perform` |
| `parts(&s)` | part → its staves → their voices, in print order | `targets::notation` |
| `events(&s, v)` | per voice: chords in order, gaps filled with rests | `targets::notation` |
| `bars(&s)` | `[(bar_no, start, len, meter)]` from `meter` lines | `targets::notation` |
| `slices(&s)` | at every onset in any voice: `(t, voice → pitches)` | `analysis` |
| `erase(&s)` | set of `(onset, midi, dur)` | `analysis` (see §9) |

`seconds` integrates piecewise: a whole note lasts `60 · 1/(unit · bpm)` seconds
under `tempo unit = bpm` (quarter = 120 → whole note = 2 s).

The `.sir` text has no functions or definitions either: abstraction belongs to the
source language and the Music IR, and the Score IR is their fully expanded result.

---

## 7. Rust types

Source of truth: `src/scoreir/mod.rs` (run `cargo doc --open`). Summary:

```rust
pub type Time = Ratio<u64>;          // whole notes; always reduced, never negative
pub type Voice = u32;
pub type Part = u32;

pub enum Letter { C, D, E, F, G, A, B }
pub struct PitchClass { pub letter: Letter, pub acc: i8 }      // acc -2..=2
pub struct Pitch { pub class: PitchClass, pub octave: i8 }     // C4 = middle C
pub enum Mode { Major, Minor }
pub struct Key { pub tonic: PitchClass, pub mode: Mode }
pub enum Instrument { Named(String), Gm(u8), Sfz(String), Drums }

pub struct Note { pub at: Time, pub dur: Time, pub voice: Voice, pub pitch: Pitch, pub vel: u8 }

pub enum Line {
    Note(Note),
    Tempo { at: Time, unit: Time, bpm: u32 },
    Meter { at: Time, num: u32, den: u32 },
    Key   { at: Time, key: Key },
    Part  { at: Time, part: Part, name: String },                           // at == 0
    Voice { at: Time, voice: Voice, part: Part, staff: Option<String> },    // at == 0
    Instr { at: Time, part: Part, instrument: Instrument },
    Pedal { at: Time, part: Part, down: bool },
    Dyn   { at: Time, voice: Voice, level: u8 },
}

pub struct Score { pub lines: Vec<Line> }             // file order
```

`u64` rationals: time is never negative, so a subtraction that would go below 0 is
a bug and panics (`overflow-checks = true` in every profile). Compare before
subtracting (`if a > b { a - b }`). Lowering of user programs should use the
`checked_*` operations and report overflow as a compile error; panics are for
internal bugs.

### Module layout

```
src/scoreir/
  mod.rs        types, Pitch::midi, Line::canonical_cmp, Score::{voices, sort_canonical}
  parse.rs      text → Score   (hand-written, line-oriented; errors carry line:col)
  print.rs      Score → text   (canonical form)
  validate.rs   §4 invariants  → Vec<Violation>
src/analysis.rs erase, slices  (§6, §9)
src/targets/    perform.rs, notation.rs: back-end interpretations (§6, targets.md)
tests/          round-trip + golden tests over docs/examples/scoreir/*.sir
```

No parser generator: each line is a few whitespace-separated tokens.

---

## 8. Lessons from the C++ prototype

The old `backend/score.{hpp,cpp}` (`flatten`) was the stand-in for this IR.
What changes and why:

| Old (`TimedNote`) | Problem | New |
|---|---|---|
| times in **seconds**, tempo baked in | metric position lost; had to thread a second clock (`obeat`) to check bars; MIDI back end emits a fake fixed 120 bpm | times in **whole notes**; `tempo` lines; `seconds()` is a view |
| pitch collapsed to **MIDI key** | spelling lost (Eb ≡ D#) — fatal for LilyPond | spelled `Pitch`; `midi()` derived |
| sustain pedal computed **inside flatten** (note lengths stretched) | pedal invisible to notation and MIDI; note lengths falsified | `pedal` control line; audio derives release from `pedal_spans()` |
| metric accent, staccato gate computed **inside flatten** | performance decisions hidden in the timing seam | not in v0 (§10); a later back-end-side `perform` pass |
| `Barline` node checked during flatten | bar errors found only after running | bar check moves to the type checker (proposal §3.2); IR has no barlines |
| voices only via a side function `flatten_voices`; visualizer grouped lanes by guessing from binding names (`leftHand`/`leftHand2`) | two code paths for the same walk; staff grouping guessed | voice number on every note; `part` and `voice` lines record grouping |
| instrument = id / gm / sfz on each note | repeated per note; no percussion | `instr` control line per part, same three forms + `drums` |

Reusable directly from the old project:

- **Instrument table** (`core/instrument.cpp`: name → GM program → `.sfz` path),
  ported to a Rust `const` table; `Instrument::Named` resolves through it.
- **MIDI writer** logic (`backend/midi.cpp`: 480 TPQN, channel-per-instrument,
  program changes) — but emit real tempo meta events from `tempo` lines.
- **Audio** (`backend/audio.cpp`): sfizz via its C API (`sfizz.h`, prebuilt
  static libs in `third_party/libs/sfizz/linux`), TinySoundFont fallback
  (`tsf.h`), miniaudio for WAV encode + playback. In Rust: compile `miniaudio.h`
  and `tsf.h` implementation units with the `cc` crate in `build.rs`, link the
  sfizz/absl archives (needs `libstdc++`), bind with `bindgen` or hand-written
  `extern "C"` declarations.
- **Visualizer** (raylib prebuilt) reads `voices()` + `seconds()`.
- **LilyPond** needs no linking. The back end only writes `.ly` text, which is
  platform-independent; rendering that text to PDF/SVG runs the external
  `lilypond` program, which has official builds for Linux, macOS and Windows.

---

## 9. Correctness link to the proposal

`erase` forgets voices, spelling and velocity:

```
erase(s) = { (at, pitch.midi(), dur) | Note{at, dur, pitch, ..} ∈ s }
```

The lowering correctness statement is then

```
erase(lower(m)) = ⟦m⟧
```

where `⟦·⟧` is the Haskore-style performance semantics of `outline.tex` §2.1.
This is a concrete theorem for the formal core and a property test in Rust
(random Music IR → lower → erase vs. direct `⟦·⟧`).

---

## 10. Deferred (not in v0)

Add only when a back end needs it, each as one new control kind or one optional
note field. Notation-only features (articulation marks, grace-note heads, slurs,
clefs, 8va, repeats) are **not** candidates: they live above this IR (§3).

| Feature | Likely form |
|---|---|
| Pan (stereo position) | `@t pan <voice> <0..127>` |
| Pitch bend (bends, glissando, microtones) | `@t bend <voice> <cents>` |
| Lyrics / rehearsal marks | `@t lyric <voice> "text"`, `@t mark "A"` |

Not planned: MIDI-only data with no musical meaning across back ends
(SysEx, bank select, aftertouch, release velocity, MPE). See §11.

---

## 11. Mapping to MIDI

The IR describes a **score**, MIDI describes a **performance**; the IR covers the
MIDI features music needs, not all of MIDI.

| Score IR | MIDI (Standard MIDI File) |
|---|---|
| note `at dur voice pitch vel` | note-on / note-off, key = `pitch.midi()`, velocity = `vel` |
| `tempo unit = bpm` | tempo meta event (µs per quarter = `60e6 / (bpm · unit · 4)`) |
| `meter n/d` | time signature meta event (`d` power of two, so exact) |
| `key T major\|minor` | key signature meta event (sharps/flats count + mode) |
| `part p "name"` | track name meta event of the part's track(s) |
| `voice v p "staff"` | — (staves are notation only) |
| `instr p gm n` / named | program change on the part's channel(s) |
| `instr p drums` | channel 10, no program change |
| `pedal p down\|up` | CC 64 = 127 / 0 on the part's channel(s) (re-pedal: 0 then 127 at the same tick) |
| `dyn v level` | CC 11 (expression) = `level` |
| — | pan, pitch bend, modulation, aftertouch, bank select, SysEx: not emitted |

Time converts at 480 ticks per quarter: `tick = round(at · 4 · 480)`.
Channels: one per part, drums on channel 10. A part whose voices have different
`dyn` levels needs one channel per distinct level (CC 11 is per channel); its
program and pedal go to each. More than 15 melodic channels is a back-end
error.

---

## 12. Part, voice and staff allocation (done by lowering)

Lowering from Music IR assigns part numbers, voice numbers and staff names with
fixed rules. No heuristics, no guessing from pitch range.

### 12.1 The problem

One hand of a piano part often plays two lines at once: a melody moving over a
held note.

```
rightHand = (e'4 f'4 g'4 a'4) :=: (c'2 c'2)
leftHand  = c1
main      = rightHand :=: leftHand
```

Treating each top-level `:=:` branch as one voice is not enough: `rightHand`
would hold E (1/4) and C (1/2) starting together, then F starting while C still
sounds — overlapping notes in one voice, which breaks invariant 5.

### 12.2 Voice rule

Walk the Music IR; the root gets voice 1.

- **Top-level `:=:`**: each branch gets a new voice number, in order.
- **Inner `:=:` that is a chord** — every branch is a single note and all have
  the same duration (`c'4 :=: e'4 :=: g'4`): stays one voice, emitted as notes
  with the same onset.
- **Any other inner `:=:`**: split. The **first branch keeps the parent's voice
  number**; every other branch gets a new voice number.
- **`:+:`**: both sides stay in the current voice.

For the example: voice 1 = melody E F G A, voice 2 = left hand C, voice 3 = held
C C. The rule is deterministic, so the same program always gets the same voice
numbers (golden tests stay stable).

### 12.3 Staff rule

- Each **top-level `:=:` branch** starts a staff.
- Every voice split out of a branch (§12.2) **inherits that branch's staff**.
- **Staff name**: the source binding name of the branch when it is a plain
  identifier (`rightHand`), otherwise `"staff1"`, `"staff2"`, … in order.

For the example, with all three voices in one part (§12.5):

```
@0  part  1 "Piano"
@0  voice 1 1 "rightHand"
@0  voice 2 1 "leftHand"
@0  voice 3 1 "rightHand"
```

The printed piano score then has two staves: treble with voices 1 (stems up) and
3 (stems down), bass with voice 2.

### 12.4 Why the IR must record staves and parts

The LilyPond back end sees only voice numbers. Without staff names it cannot
tell that voices 1 and 3 share a staff and would print three staves; guessing
from pitch range fails whenever the hands cross. Lowering *knows* the grouping
(voice 3 came out of `rightHand`), and by the design rule — keep only what a back
end cannot recover — that knowledge must be written into the IR.

The same argument applies one level up. Four piano staves may be one piano four
hands, two pianos, or a piano and an organ; a back end cannot tell, and guessing
from instrument names breaks on exactly these cases. Which staves belong to one
player is known to the source program, so it is recorded as `part`.

`part` describes the music (who plays it), not the page. Braces and names follow
from it in the notation back end; MIDI and audio use it for the instrument, the
pedal and track names. Pure layout (staff size, page breaks, bracket style) stays
out of the IR.

### 12.5 Part rule

- A part comes from the source program stating **what one player plays**. Every
  voice lowered from that music is declared with that part number; the part
  name comes from the source (its instrument or binding name), made distinct
  (`"Piano I"`, `"Piano II"`) if needed.
- Staves inside a part follow §12.3, applied to the part's music: each top-level
  `:=:` branch of it is a staff.
- **Default** when the source states no parts: each top-level `:=:` branch is a
  part with one staff, named after the branch as in §12.3. This prints exactly as
  before parts existed: no staves are joined.
- **Instrument and pedal** markings in the source become `instr` / `pedal` lines
  of the part they occur in. A part plays one instrument at a time: two branches
  of one part asking for different instruments at the same time is a compile
  error. Pedal markings in any branch of a part apply to the whole part.

**Open:** how the source language states parts is a front-end decision. Until
it exists, the default rule applies, and generated or hand-written `.sir` files
declare parts directly.
