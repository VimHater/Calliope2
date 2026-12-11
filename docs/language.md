# Source language — design log

Status: surface design decided (10/10) · 2026-12-10 · next: grammar and lowering · lowers to: [`scoreir.md`](scoreir.md)

The source language is redesigned from the old prototype (`~/Projects/Calliope`,
`docs/syntax.md` and `language_spec.md` there). This file records each decision,
the problem it solves, and the alternatives that were turned down. Decisions are
taken in order; later ones build on earlier ones.

## Problems with the prototype syntax

| # | Problem |
|---|---|
| 1 | Any word shaped like a pitch is a pitch, so `c`, `f`, `e4`, `a` cannot be names (dynamics spelled `forte`, type variables forced to `t`, instruments capitalised). |
| 2 | `,` is octave-down, so `[a, b, c]` silently parses as one element (A2 B2 C3). |
| 3 | `<` opens a chord or means less-than depending on the space after it. |
| 4 | A run of notes cannot cross a line break; long pieces fill with `:+:`. |
| 5 | Durations do not carry over; an unmarked note is always a quarter. |
| 6 | Octaves as tick runs (`c''''`), bare `c` = C3, while the Score IR uses `C4` = middle C. |
| 7 | Context (tempo, key, instrument, dynamics, pedal) is nested function application: parentheses everywhere. |
| 8 | Two layout rules: the offside rule for code, "one line" for notation. |
| 9 | No syntax for parts, voices or staves (`scoreir.md` §12.5). |

## Agenda

1. Where notation lives — **decided**
2. Music types — **decided**
3. Surface syntax of the term language — **decided**
4. Note literals: pitch, octave, duration — **decided**
5. Rests, chords, ties, tuplets, barlines, splicing — **decided**
6. Sequence and parallel — **decided**
7. Parts, voices, staves — **decided**
8. Context: tempo, meter, key, instrument, dynamics, pedal — **decided**
9. Files and modules — **decided**
10. Key spelling — **decided**
11. Grammar — *draft* in [`grammar.md`](grammar.md)

## 1. Where notation lives — notation blocks

**Decision.** Notes are written only inside notation blocks `{| … |}` (the
delimiter was settled in decision 3). A block is
a music expression (a `Line` or `Music`, decision 2). Outside blocks the language is ordinary code, with
no reserved pitch-shaped words.

```
def melody := {| c'4 d' e' f' | g'2 g' |}

def f (a : Interval) := transpose a melody   -- `f`, `a`, `e4` are ordinary names

def subject := {|
  e''16 dis'' e'' b' d'' c'' | a'8 r16 c' e' a' |
  b'8 r16 e' gis' b' |
|}
```

(Written here in the old LilyPond spelling; decision 4 replaces it.)

**Why.** Problems 1–4 and 8 all come from notes and code sharing one token
space. Inside a block the lexer reads notation only, so:

- names outside are unrestricted (1);
- `,`, `<`, `'` and digits mean notation inside and nothing else (2, 3);
- a block spans lines freely; no continuation rule (4, 8);
- state that notation needs (a carried-over duration, octave or key) has an
  obvious scope: the block (5).

**Rejected.**

- *Mixed, with patches* (the prototype's O1 "no delimiter"): keeps problem 1;
  each other problem needs its own special rule.
- *Mixed, with uppercase scientific pitches* (`C4`, `F#5`): frees lowercase
  names, but digits after a pitch then clash with durations and numbers, and a
  run of notes still needs a line rule.

Code is spliced into a block with `$name` / `$(expr)` (decision 5).

## 2. Music types — structure split, payload parameter

**Decision.** Music is typed along two axes:

- **Structure:** `Line a` is one voice: notes, chords and rests in sequence.
  `Music a` is anything else: lines in parallel, parts, context. A `Line` is
  accepted wherever `Music` is (through one type class; no subtyping).
- **Payload:** the parameter says what each note carries, as in Haskore /
  Euterpea's `Music a`.

| Type | Meaning | Playable |
|---|---|---|
| `Line Pitch`, `Music Pitch` | finished music: spelled pitches with octaves | yes |
| `Line PitchClass` | a contour without octaves, e.g. `{ c d e g }` | no: place it first, e.g. `at 'c4 motif` |
| `Line Unit` | a rhythm without pitches | no: combine with pitches |
| `Pitch`, `PitchClass`, `Interval`, `Dur` | single values | — |

Operations that only change payloads (`transpose`, `map`) work on every
payload through `Functor`-style mapping and type classes; operations that need
one voice (`invert`, `retrograde` as a melody) take a `Line`.

**What goes in types, and what does not.** Structural properties (does it have
pitches? octaves? rhythm? one voice or several?) are types: they decide which
operations make sense. Quantitative properties (length in bars, fitting the
meter, instrument range, key) are checked when lowering to the Score IR, with
ordinary error messages, never encoded in types.

**Why.**

- *Brevity without hidden context.* A short block that leaves out octaves is a
  different type (`Line PitchClass`), not a `Line Pitch` whose meaning depends
  on where it is used. It cannot be played until placed explicitly. A finished
  block (`Line Pitch`) is self-contained: octave and duration carry over only
  inside it and are fully resolved at its end; a spliced value never inherits
  context from the block around it.
- *Misuse is a type error at the call site*, not a run-time failure deep in a
  library (Euterpea's `invert` fails at run time through `lineToList` when given
  music that is not a single line).
- *`Line` maps directly to a Score IR voice*, so voice allocation (`scoreir.md`
  §12) follows from types instead of heuristics.

**Rejected.**

- *One `Music` type* (Haskore's choice). Haskore wanted an algebra closed under
  every operation (laws such as associativity of `:+:`, `retro . retro = id`),
  one fold for every function (good for teaching), and it lived inside Haskell
  98, which has no subtyping. Our goals differ: we are a standalone language
  with our own checker, and the back end needs structure (voices, staves). The
  laws still hold within each type.
- *Properties in types* (`Line (Bars 4)`, `Music (InKey D)`): needs dependent or
  refinement types for checks that lowering already makes with clearer errors.

## 3. Term syntax — a fixed subset of Lean 4

**Decision.** The code outside notation blocks uses Lean 4's spelling for the
constructs we have, so a music-theory prototype written in Lean ports with
near-zero edits. The grammar is fixed: no `notation`, `macro` or `syntax`
commands, no `do` or tactic blocks, no dependent types (the type system is
Hindley–Milner with type classes; decision 2).

```lean
inductive Quality where
  | perfect | major | minor | augmented | diminished

structure Interval where
  steps : Int
  semis : Int

def quality : Interval -> Quality
  | ⟨0, 0⟩ => .perfect
  | ⟨2, 4⟩ => .major
  | _      => .minor

def development (subject : Line Pitch) : Music Pitch :=
  subject :=: (invert subject).transpose P5

def main : Music Pitch :=
  let melody := {| c4:8 d e f g:2 |}
  melody :=: bass
where
  bass := {| c3:1 |}
```

(The note spelling is settled in decision 4, the operators in decision 6.)

**Constructs taken from Lean:** `def`, `structure`, `inductive`, `class`,
`instance`, `namespace` / `open`, `import`; binders `(x : T)`; `fun x => e`;
`match e with | p => e`; equation-style `def f : A -> B | p => e`; `let x := e`;
`where`; `if … then … else`; anonymous constructors `⟨a, b⟩`; `.ctor` and
`x.f` dot notation (resolved by the type checker); structure literals
`{ x := 1, y := 2 }`; `|>` and `<|`; `--` and `/- … -/` comments.

**ASCII only, except `⟨ ⟩`.** Every token is ASCII, with one explicit
exception: Lean's anonymous-constructor brackets `⟨a, b⟩` are accepted (as is
the ASCII form `.mk a b`). Other non-ASCII text is allowed only inside strings
and comments. Lean's other Unicode tokens are written in their ASCII forms
(`->`, `=>`, `!=`), which are valid Lean too, so a Lean prototype written that
way ports unchanged. Table in `grammar.md` §1.1.

**Notation blocks are `{| … |}`.** Plain `{ }` stays Lean's (structure literals,
and implicit binders if they are ever needed; with Hindley–Milner, type
variables are implicit anyway). The lexer switches to notation mode at `{|` and
back at `|}`; no lookahead.

**Parsing.** Hand-written recursive descent with a precedence parser for
operators (fixed table). Lean has no Haskell-style layout algorithm (no
inserted braces); it uses a few local position checks, and we keep only these:

1. A top-level declaration starts with a keyword in column 0 and ends before
   the next token in column 0.
2. Function arguments on a following line must be to the right of the start of
   the application (Lean's `colGt`).
3. `match` arms start with `|`; arms belong to the innermost `match`
   (parenthesise a nested `match` to end it early, as in Lean).
4. `let x := e` followed by a new line at the `let`'s column or further: the
   new line is the body (`;` also works).
5. `where` at the declaration's column introduces local definitions.

**Why.** You plan to prototype the music theory in Lean, so matching its
syntax makes that prototype directly reusable, and Lean's syntax reads better
than Haskell's for definitions with typed binders. What makes Lean hard to
parse is its extensible syntax (grammar changing mid-file) and its `do` /
tactic layout; both are left out. The remaining position rules are column
comparisons, not a layout algorithm.

**Rejected.**

- *Haskell syntax* (the prototype): not wanted; also needs the offside rule
  with inserted braces.
- *Lean-flavoured without column rules* (`end`, mandatory `;`): simplest
  parser, but Lean code would need edits when ported.
- *`{ }` for notation with lookahead* (`{ x :=` means structure): the lexer
  would have to peek ahead to pick a mode, and a typo could flip the meaning.
- *`[| … |]`*: also unambiguous, further from Lean's visual vocabulary.

## 4. Note literals — scientific pitch, carried octave and duration

**Decision.**

```
{| e5:16 d# e d# e b4 d5 c |
   a4:8 r:16 c e a |
   b:8 r:16 e g# b |}          -- Line Pitch (Für Elise, bars 1–3)

{| c:8 d e g |}                 -- Line PitchClass: no octave anywhere
```

A note is `letter accidental? octave? (':' duration)?`:

| Part | Spelling | Notes |
|---|---|---|
| letter | `a`–`g`, or `do re mi fa sol la si` | lowercase; one naming per block (below) |
| accidental | `#`, `##`, `b`, `bb` | `bb4` is B♭4, `eb` is E♭; notes are separated by spaces, so this is unambiguous |
| octave | integer, may be negative | scientific: `c4` is middle C, as in the Score IR (`c-1` is MIDI 0) |
| duration | `:` then `1 2 4 8 16 32 64 128`, then dots | `:4.` is a dotted quarter; tuplet durations: decision 5 |

**Solfège alias (fixed do).** The syllables `do re mi fa sol la si` may be
used instead of the letters `c d e f g a b`, with the same accidentals, octave
and duration: `re5:4 sol4:8 la si do5` is `d5:4 g4:8 a b c5`, and `sib4` is
B♭4. *Fixed* do: `do` is always C, whatever the key. Rules:

- One naming per block: a block uses letters or syllables, not both (a clear
  error points at the first note that switches).
- `fmt` keeps the naming the block was written in.
- Diagnostics and the Score IR always use letter names (`D5`), the one
  spelling shared by the whole pipeline.
- Regional variants (`so`, `ti`, Vietnamese `son`) are not accepted, to keep a
  single alias; easy to add later.
- Movable do (`do` = the key's tonic) is not part of this alias; it belongs to
  the key-spelling question (open item 5).

**Carry-over, inside one block only.**

- *Octave:* a note without one takes the last octave number written in the
  block (not the nearest octave). Chords follow the same rule: `<c4 e g>` is
  C4 E4 G4.
- *Duration:* a note or rest without one takes the previous one in the block.
  The first note or rest of a block must state its duration; there is no
  silent default.
- *Type:* if the block's first pitched note has an octave, the block is a
  `Line Pitch` and later notes may omit theirs. If it has none, the block is a
  `Line PitchClass` and no note may have one. Mixing is an error.
- Carried state never crosses `|}` or a spliced value (decision 2): a block is
  fully resolved where it is written.

**Known trap.** `{| a4:8 b c |}` is A4 B4 **C4**, a falling seventh: crossing
B→C upward needs `c5`. Accepted for the simpler rule ("last number written");
it is audible and visible at once, and error messages name the octave.

**Why.**

- One pitch naming through the whole pipeline: source, Score IR, error
  messages, MIDI and theory books all say C4 = middle C.
- `#` and `b` are universally known and short.
- "Last number written" is local and predictable: editing a note without an
  octave never changes another note (unlike LilyPond's relative mode).
- The octave/no-octave split gives decision 2's `Line PitchClass` a natural
  spelling.

**Rejected.**

- *Octave on every note:* nothing ever depends on a neighbour, but ~15% longer
  and noisy in high or low passages.
- *LilyPond absolute* (`dis''16`): tick counting, bare `c` = C3 (off by one
  from the IR), Dutch accidentals, no way to write an octave-less contour.
- *LilyPond relative:* shortest, but a note's octave depends on its
  predecessor, so one edit can shift everything after it, and each block
  needs an anchor.
- *Duration default quarter* or *no carry-over:* either a silent default at the
  start of a block, or the same duration repeated on every note.
- *Duration letters* (`:q`, `:e`, `:h`, so digits only mean octaves) and an
  aligned one-bar-per-line `fmt` layout were offered for readability and not
  taken for now.

## 5. Inside a block — rests, chords, ties, tuplets, barlines, splicing

**Decision.**

```
{| r:4 c4:8 d <c4 e g>:2 |          -- rest, notes, a chord (one duration)
   e:4~ e:8 f 3/2[ g:8 a b ] |      -- tie, triplet
   $motif $(transpose M2 motif) | |}  -- spliced code
```

| Element | Spelling | Rules |
|---|---|---|
| rest | `r`, `r:8` | carries and sets the duration like a note; no octave |
| chord | `<c4 e g>:2` | one event, one duration after `>`; octave carry runs through it (`<c4 e g>` is C4 E4 G4) |
| tie | `c4:4~ c:8` | joins equal pitches into one sounding note (across barlines too) |
| tuplet | `3/2[ d:8 e f ]` | `n/m[ … ]`: the contents play in `m/n` of their written length; written durations inside are the plain values; nests; any ratio (`5/4[ … ]`). Octave and duration carry in and out (they are visible notes of the same block). An exact duration such as `:12` (1/12 of a whole) is also accepted. |
| barline | `\|` | optional; checked (below). A barline just before the end is written `\| \|}` |
| splice | `$name`, `$(expr)` | inserts a `Line` or `Music` value; already resolved, and the block's carried octave and duration skip over it |

**Barlines are checked.** A `|` asserts that the time at that point is a bar
boundary. The block itself knows no meter (meter is context, decision 8), so
the check happens when the music is placed in a piece and lowered: each `|`
must fall on a barline of the meter in force there. This also handles pickups:
a block starting with an upbeat simply has its first `|` after the upbeat.
Error: `bar 3: the barline at @11/4 is 1/4 into the bar (meter 3/4)`.

**Type of a block.** A block of notes, rests, chords and tuplets is a `Line`.
Splicing a `Music` value (several voices) makes the block a `Music`. All
pitched content must share one payload (`Pitch` or `PitchClass`).

**Why.**

- Tuplet brackets match how musicians read and think ("three in the time of
  two"), nest, and allow any ratio, while exact durations remain for quick
  one-offs and generated code.
- `$` keeps names inside a block from ever clashing with pitch letters (the
  problem decision 1 removed), and marks clearly where code enters notation.
- Checked barlines catch the most common transcription mistake (a bar that
  does not add up) at compile time, with the bar number.

**Rejected.**

- *Tuplets only as exact durations* (`:12`): smallest grammar, but unfamiliar,
  and odd ratios need fractions like `:3/40`.
- *Tuplets only as a function* (`$(triplet …)`): interrupts the notes for
  something very common.
- *Bare names inside blocks*: `motif` would work, but a phrase named `dab` or
  `bb` would be read as notes.
- *Visual-only barlines*: mistakes would surface only in the engraving.

## 6. Sequence and parallel — Haskore's `:+:` and `:=:`

**Decision.**

```lean
def phrase := motif :+: motif.transpose M2 :+: cadence   -- one after another
def piece  := melody :=: bass                            -- at the same time
def rh     := {| c5:4 |} :+: ({| d5:2 e:4 |} :=: {| b4:4 g a |}) :+: {| f5:4 |}
```

- `a :+: b`: `b` starts when `a` ends. `a :=: b`: both start together.
- Precedence: `:+:` binds tighter than `:=:`, both right-associative, so
  `a :+: b :=: c` is `(a :+: b) :=: c`. (Exact levels with the operator table.)
- Typing: `Line a :+: Line a` is a `Line a`; any `:=:` gives `Music a`; a
  `Line` next to a `Music` is lifted (decision 2's class).
- Lexing: maximal munch, so `def p := a :=: b` reads `:=`, then `:=:`.
- **No parallel syntax inside notation blocks.** Several voices are written as
  separate blocks and combined with `:=:`; a block stays one voice (or a
  splice makes it `Music`).

**Why.** The Haskore operators are distinct from every Lean operator (`++` is
list and string append, `|||` bitwise or, `&&`/`||` boolean), so a music
expression is recognisable at a glance and no instance overlaps with a Lean
meaning. Keeping parallel out of blocks keeps the notation grammar small and
each block a single voice, which matches decision 2's `Line`.

**Rejected.** `++` (reads as list append; would overlap with Lean's `HAppend`
for lists of notes); `>>`; `‖` / `|||` and `&` for parallel; LilyPond-style
`<< a // b >>` inside blocks.

## 7. Parts, voices, staves — a `Score` structure

**Decision.** Music values say *what* is played; a separate `Score` value says
*who* plays it. `Score` and `Part` are ordinary structures written as Lean
structure literals:

```lean
structure Part where
  name       : Option String := none     -- default: the instrument's name
  instrument : Instrument   := "Piano"  -- the instrument at the start
  staves     : List (Music Pitch)        -- required, at least one

structure Score where
  title : Option String := none
  tempo : Tempo      := 120              -- quarter = 120 (decision 8)
  meter : Meter      := 4/4
  key   : Key        := .c .major
  parts : List Part                      -- required

def main : Score := {
  title := "Minuet in G",
  parts := [
    { instrument := "Violin", staves := [melody] },
    { instrument := "Piano",  staves := [rightHand, leftHand] } ] }

def tiny : Score := { parts := [{ staves := [melody] }] }
```

| Score IR | Source |
|---|---|
| part | one `Part` in `parts`, in order |
| part name | `name`, or the instrument's name made distinct ("Piano I", "Piano II") |
| staff | one element of `staves`; names are generated (`staff1`, …), never printed |
| voice | each `Line` inside a staff's music (decision 2) |

- A part with two or more staves prints as one braced system (a grand staff).
- `instrument` is the instrument in force at the start; changes during the
  piece, pedal and dynamics are context inside the music (decision 8).
- `main` may also be a `Music Pitch`: then Score IR §12.5's default applies
  (each top-level `:=:` branch is a part with one staff, no grand staff).
- Required fields and the "at least one staff" rule are checked when the score
  is lowered, with a message naming the part.

**Voices from types.** Every `Line` is a voice, so the heuristics of Score IR
§12.2 (spotting chords among `:=:` branches, splitting inner `:=:`) are no
longer needed for chords: chords are written inside lines (`<c4 e g>`). **Open:**
what a sequence of `Music` values means for voice numbering
(`(a :=: b) :+: (c :=: d)`: does `c` continue `a`'s voice?). Settled with the
lowering design.

**Why.** Separating the music from the orchestration keeps music values
reusable (the same `melody` can be given to a violin or a flute), uses Lean's
structure syntax with defaults instead of new syntax, and states parts and
staves explicitly instead of inferring them, as Score IR §12.4 requires.

**Rejected.**

- *`part` / `staff` combinators inside the music* (like the prototype's
  `onInstrument`): mixes "who" into "what", and the structure has to be found
  by walking the expression.
- *Parts only from the default rule*: piano music would never print on a grand
  staff.

## 8. Context — `Score` fields at the start, `\marks` in blocks

**Decision.** The settings in force at `@0` for the whole piece (tempo, meter,
key) are `Score` fields with defaults. Everything that happens *at a point in
time* is a mark inside a notation block, written `\name`, LilyPond style. A
mark applies at the current time of the block (before the next note).

```lean
def main : Score := {
  tempo := 112, meter := 3/4, key := .g .major,
  parts := [{ instrument := "Violin", staves := [melody] }, …] }

def melody := {| \p d5:4 g4:8 a b c5 | \< d:4 g4 g | \f e5:4 c:8 d e f# |
                 \tempo 100 g5:4 g4 g |}
def lh     := {| \ped g2:2. | \ped b | \unped c3:2. |}
```

| Mark | Score IR | Applies to |
|---|---|---|
| `\ppp` … `\fff`, `\dyn 70` | `dyn` level | the block's voice |
| `\<`, `\>` | `dyn` steps ramping to the next dynamic mark | the block's voice |
| `\ped`, `\unped` | `pedal down` / `up`; `\ped` while down re-pedals | the whole part |
| `\instr "Violin"`, `\instr gm 40` | `instr` | the whole part |
| `\tempo 80`, `\tempo 4. = 60` | `tempo` | the whole piece |
| `\meter 3/4` | `meter` | the whole piece |
| `\key d major` | `key` | the whole piece |

- `\` cannot start a note, rest, chord or splice, so marks never clash.
- A piece-wide mark (tempo, meter, key) in any part's music changes the whole
  piece; two parts asking for different values at the same time is a compile
  error (Score IR allows one control per slot).
- Names follow the `Score` fields (`\meter`, `\instr`), not LilyPond's
  (`\time`, `\set Staff.instrumentName`).
- Instrument names are strings (`"Violin"`, also in `Part.instrument`),
  checked against the instrument table when the score is lowered.
- The exact dynamic levels (`\mf` = ?) and the ramp step for hairpins are set
  with the lowering design, consistent with the LilyPond back end's bands
  (`targets.md` §5.4) so that marks round-trip.
- **Open:** a mark followed by a spliced `Music` value of several voices
  (`{| \f $m |}`): whether a dynamic then applies to all of `m`'s voices.

**Why.** Piece-wide starting settings belong to the piece, not to one part's
melody, and as fields they get defaults and stay out of reusable music values.
Point-in-time marks belong where the time is: next to the notes, as a
transcriber reads them off the page. No nested function calls (problem 7);
LilyPond users already know `\p`, `\<`, `\tempo`.

**Rejected.** First tempo/meter/key as marks in the music (the piece's settings
would live inside some melody, and parts could disagree); `!name` marks;
`[name]` marks (`[` already opens tuplets); the prototype's wrapping
combinators (`tempo 120 (inKey … m)`).

## 9. Files and modules — Lean-style `import` and `namespace`

**Decision.**

```lean
import Theory.Scales          -- loads Theory/Scales.cal from the project root
open Theory

namespace Minuet
def melody := {| d5:4 g4:8 a b c5 |}
end Minuet
```

- Source files end in `.cal`. `import A.B` loads `A/B.cal`, resolved from the
  project root (the directory of the main file, until projects get a manifest).
- `namespace` / `end`, `open`, and qualified names `Theory.major` work as in
  Lean. Imports must come first in a file; cycles are an error.
- The standard library's prelude is imported implicitly.

**Why.** Same as Lean, so the Lean prototype's file and namespace layout
carries over; namespaces keep names from different files apart.

**Rejected.** The prototype's textual `#load` (no namespaces; names from
different files collide).

## 10. Key spelling — always literal

**Decision.** A note means exactly what is written: a bare letter (or syllable)
is natural, whatever the key of the piece or a `\key` mark. In G major the
leading tone is written `f#`.

```
{| d5:4 g4:8 a b c5 | e5:4 c:8 d e f# |}    -- f# written out
```

**Why.** The simplest rule, fully local (decision 2), and what is written is
what the Score IR holds. No dependency on a key stated elsewhere.

**Can be extended later without breaking anything.** If writing pieces by
hand shows literal spelling to be tedious (keys with many sharps or flats,
where a forgotten accidental is a silent wrong note), a per-block `\sig g major`
can be added: bare letters after it take the signature's accidentals, `fn`
forces a natural, and blocks without `\sig` read exactly as today. The reverse
change (key-relative first, literal later) would change the meaning of existing
files, so literal is the safe starting point. Revisit after a few pieces have
been written by hand.

**Planned: scale degrees as a payload.** Key-relative writing (movable do) gets
its own type instead of changing how letters read: a `Line Degree` holds scale
degrees and cannot be played until placed in a key, like `Line PitchClass`
needs an octave:

```lean
def tune : Line Degree := …            -- degrees, no key
def inG  := tune.inKey (.g .major)     -- Line Pitch
```

Designed together with the music-theory standard library (likely ported from
the Lean prototype). Its spelling must not collide with the fixed-do alias of
decision 4, where `sol` is always G (open item 5).

**Rejected.**

- *A per-block signature* (`\sig g major`, bare letters take its accidentals,
  `fn` forces a natural): matches reading sheet music and saves accidentals in
  sharp- and flat-heavy keys, but a bare letter's meaning would depend on a line
  further up.
- *The same plus paper's bar rule* (an accidental holds until the barline):
  closest to the page, but depends on optional barlines and is error-prone.
- *Following the piece's key* (the prototype's "floating natural"): a block's
  meaning would depend on where it is placed, against decision 2.

## Putting it together

The minuet used to test the LilyPond back end, written in the new syntax:

```lean
namespace Minuet

def violin := {|
  \mp d5:4 g4:8 a b c5 | d:4 g4 g | e5:4 c:8 d e f# | g:4 g4 g |
  \mf 3/2[ c5:8 d c ] b4:4 a | \< b:4 c5:8 b4 a g | a:4 b:8 a f#:4 | \f g:2. |}

def chords := {| r:4 <b3 d4>:2 | r:4 <b3 d4>:2 | r:4 <c4 e>:2 | r:4 <b3 d4>:2 |
                 r:4 <c4 e a>:2 | r:4 <b3 d4>:2 | r:4 <c4 f#>:2 | <b3 d4 g>:2. |}

def bass := {| \ped g2:2. | \ped b | \ped c3 | \ped b2 |
               \ped a | \ped g | \ped d3 | \ped g2 \unped |}

def main : Score := {
  title := "Minuet in G",
  tempo := 112, meter := 3/4, key := .g .major,
  parts := [
    { instrument := "Violin", staves := [violin] },
    { instrument := "Piano",  staves := [chords, bass] } ] }

end Minuet
```

## Open items

Collected from the decisions above, to settle with the grammar and the lowering
design:

1. Voice numbering when `Music` values are sequenced: `(a :=: b) :+: (c :=: d)`
   (decision 7).
2. A dynamic mark before a spliced multi-voice `Music` (decision 8).
3. Exact dynamic levels and the hairpin ramp step (decision 8).
4. ~~ASCII spellings and the operator table~~: settled in `grammar.md`
   (ASCII only; Lean's precedence levels).
5. Scale degrees (`Line Degree`, decision 10): spelling, so that it does not
   collide with the fixed-do alias (`sol` is G there).
6. The standard library's first contents (intervals, scales, `transpose`,
   `invert`, `at`). Prototyped in Lean in [`lean/`](../lean/): `Theory/` is
   written in the Calliope subset of Lean (`lean/SUBSET.md`, checked by
   `lean/check-subset.sh`) and ports unchanged; `Proofs/` holds its laws.
   Started 2026-12-11 with pitches and spelled intervals.
