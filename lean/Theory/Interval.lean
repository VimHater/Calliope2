/-
Spelled intervals: the distance between two spelled pitches in both
coordinates of `Theory.Pitch`.

- `steps`: staff steps (0 = unison, 2 = a third, 7 = an octave); negative goes down.
- `semis`: semitones.

So `C4 -> E4` is `⟨2, 4⟩` (a major third) and `C4 -> Fb4` is `⟨3, 4⟩` (a
diminished fourth): same sound, different interval. Every interval is a pair of
integers, so adding, negating and transposing are exact and spelling-preserving.
-/
import Theory.Pitch

namespace Theory

structure Interval where
  steps : Int
  semis : Int
  deriving Repr, BEq, DecidableEq

namespace Interval

def zero : Interval := ⟨0, 0⟩

def add (x y : Interval) : Interval := ⟨x.steps + y.steps, x.semis + y.semis⟩

def neg (x : Interval) : Interval := ⟨-x.steps, -x.semis⟩

def sub (x y : Interval) : Interval := add x (neg y)

end Interval

instance : Add Interval where
  add := Interval.add

instance : Neg Interval where
  neg := Interval.neg

instance : Sub Interval where
  sub := Interval.sub

-- Named simple intervals (quality letter, then number).
def P1 : Interval := ⟨0, 0⟩
def m2 : Interval := ⟨1, 1⟩
def M2 : Interval := ⟨1, 2⟩
def m3 : Interval := ⟨2, 3⟩
def M3 : Interval := ⟨2, 4⟩
def P4 : Interval := ⟨3, 5⟩
def A4 : Interval := ⟨3, 6⟩
def d5 : Interval := ⟨4, 6⟩
def P5 : Interval := ⟨4, 7⟩
def m6 : Interval := ⟨5, 8⟩
def M6 : Interval := ⟨5, 9⟩
def m7 : Interval := ⟨6, 10⟩
def M7 : Interval := ⟨6, 11⟩
def P8 : Interval := ⟨7, 12⟩

/-- Semitones of the perfect or major interval of a simple step count (0..6). -/
def majorSemis (simpleSteps : Int) : Int :=
  if simpleSteps == 0 then 0
  else if simpleSteps == 1 then 2
  else if simpleSteps == 2 then 4
  else if simpleSteps == 3 then 5
  else if simpleSteps == 4 then 7
  else if simpleSteps == 5 then 9
  else 11

/-- Unisons, fourths, fifths (and their octaves) are perfect; the rest are
major or minor. -/
def isPerfectClass (simpleSteps : Int) : Bool :=
  simpleSteps == 0 || simpleSteps == 3 || simpleSteps == 4

inductive Quality where
  | perfect
  | major
  | minor
  /-- Augmented `n` times (`1` = A, `2` = AA). -/
  | augmented (n : Nat)
  /-- Diminished `n` times. -/
  | diminished (n : Nat)
  deriving Repr, BEq, DecidableEq

namespace Quality

def name : Quality -> String
  | perfect => "P"
  | major => "M"
  | minor => "m"
  | augmented n => String.join (List.replicate n "A")
  | diminished n => String.join (List.replicate n "d")

end Quality

namespace Interval

/-- `true` for intervals going down (negative staff steps, or a downward
unison such as `⟨0, -1⟩`). -/
def isDescending (x : Interval) : Bool := x.steps < 0 || (x.steps == 0 && x.semis < 0)

/-- The same interval going up. -/
def up (x : Interval) : Interval := if x.isDescending then neg x else x

/-- Semitones of the perfect or major interval with these staff steps
(any non-negative count: `P8` = 12, `M9` = 14). -/
def referenceSemis (steps : Int) : Int := 12 * (steps / 7) + majorSemis (steps % 7)

/-- Quality of an interval, read on its upward form. -/
def quality (x : Interval) : Quality :=
  let u := up x
  let diff := u.semis - referenceSemis u.steps
  if isPerfectClass (u.steps % 7) then
    if diff == 0 then .perfect
    else if diff > 0 then .augmented diff.toNat
    else .diminished (-diff).toNat
  else
    if diff == 0 then .major
    else if diff == -1 then .minor
    else if diff > 0 then .augmented diff.toNat
    else .diminished (-diff - 1).toNat

/-- Interval number: unison 1, second 2, …, octave 8, ninth 9. -/
def number (x : Interval) : Int := (up x).steps + 1

/-- `M3`, `P5`, `d4`, `AA6`, `m10`; descending ones get a `-` (`-P5`). -/
def name (x : Interval) : String :=
  (if x.isDescending then "-" else "") ++ x.quality.name ++ toString x.number

/-- Within an octave: steps 0..6 (an octave or more is reduced; a descending
interval is turned into the upward interval to the same pitch class). -/
def simple (x : Interval) : Interval :=
  let octaves := x.steps / 7
  ⟨x.steps - 7 * octaves, x.semis - 12 * octaves⟩

/-- Inversion: what it takes to reach the octave above (`M3` -> `m6`,
`P4` -> `P5`). -/
def invert (x : Interval) : Interval := sub P8 (simple x)

end Interval

instance : ToString Interval where
  toString x := x.name

namespace Pitch

/-- The pitch `x` above `p` (below, if `x` is descending), keeping spelling:
the letter moves by `x.steps`, the accidental makes up the semitones. -/
def transpose (p : Pitch) (x : Interval) : Pitch :=
  let n := natural (p.step + x.steps)
  ⟨n.letter, p.midi + x.semis - n.midi, n.octave⟩

/-- The interval from `p` to `q`. -/
def intervalTo (p q : Pitch) : Interval := ⟨q.step - p.step, q.midi - p.midi⟩

end Pitch

end Theory
