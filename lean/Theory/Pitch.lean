/-
Spelled pitches, matching the Score IR (`docs/scoreir.md`): a letter, an
accidental in semitones, and a scientific octave (`C4` is middle C, MIDI 60).

Two coordinates describe a pitch:
- `step`: its staff position, `octave * 7 + letter index` (C4 = 28);
- `midi`: its sounding key, `12 * (octave + 1) + semitone of the letter + accidental`.
`B#3` and `C4` share `midi` 60 but differ in `step` (27 vs 28): spelling is kept.
-/

namespace Theory

inductive Letter where
  | c | d | e | f | g | a | b
  deriving Repr, BEq, DecidableEq

namespace Letter

/-- Position in the octave: `c` = 0 … `b` = 6. -/
def index : Letter -> Int
  | c => 0
  | d => 1
  | e => 2
  | f => 3
  | g => 4
  | a => 5
  | b => 6

/-- Semitones above C of the natural note. -/
def semitone : Letter -> Int
  | c => 0
  | d => 2
  | e => 4
  | f => 5
  | g => 7
  | a => 9
  | b => 11

/-- The letter at a staff position, counting from C (any integer; wraps). -/
def ofIndex (n : Int) : Letter :=
  let r := n % 7
  if r == 0 then c
  else if r == 1 then d
  else if r == 2 then e
  else if r == 3 then f
  else if r == 4 then g
  else if r == 5 then a
  else b

def name : Letter -> String
  | c => "C"
  | d => "D"
  | e => "E"
  | f => "F"
  | g => "G"
  | a => "A"
  | b => "B"

end Letter

/-- A pitch without octave: `Eb`, `F#`. -/
structure PitchClass where
  letter : Letter
  /-- Semitones: `-1` flat, `0` natural, `1` sharp, `2` double sharp, … -/
  acc : Int
  deriving Repr, BEq, DecidableEq

/-- A spelled pitch in scientific notation. -/
structure Pitch where
  letter : Letter
  acc : Int
  octave : Int
  deriving Repr, BEq, DecidableEq

def accidentalName (acc : Int) : String :=
  if acc > 0 then String.ofList (List.replicate acc.toNat '#')
  else String.ofList (List.replicate (-acc).toNat 'b')

namespace PitchClass

def name (p : PitchClass) : String := p.letter.name ++ accidentalName p.acc

end PitchClass

namespace Pitch

/-- Staff position: `octave * 7 + letter index`. -/
def step (p : Pitch) : Int := p.octave * 7 + p.letter.index

/-- MIDI key number (may fall outside 0..127). -/
def midi (p : Pitch) : Int := 12 * (p.octave + 1) + p.letter.semitone + p.acc

/-- The natural note at a staff position. -/
def natural (step : Int) : Pitch := ⟨Letter.ofIndex step, 0, step / 7⟩

def pitchClass (p : Pitch) : PitchClass := ⟨p.letter, p.acc⟩

/-- `C#4`, `Bb3`, as in the Score IR. -/
def name (p : Pitch) : String := p.letter.name ++ accidentalName p.acc ++ toString p.octave

end Pitch

instance : ToString Pitch where
  toString p := p.name

instance : ToString PitchClass where
  toString p := p.name

end Theory
