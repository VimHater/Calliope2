/-
Laws of spelled intervals and transposition (Lean-only; not ported).
-/
import Theory.Interval

namespace Theory

/-- Adding intervals adds their staff steps. -/
@[simp] theorem Interval.steps_add (x y : Interval) : (x + y).steps = x.steps + y.steps := rfl
/-- Adding intervals adds their semitones. -/
@[simp] theorem Interval.semis_add (x y : Interval) : (x + y).semis = x.semis + y.semis := rfl
/-- Negating an interval negates its staff steps. -/
@[simp] theorem Interval.steps_neg (x : Interval) : (-x).steps = -x.steps := rfl
/-- Negating an interval negates its semitones. -/
@[simp] theorem Interval.semis_neg (x : Interval) : (-x).semis = -x.semis := rfl

/-- Two intervals are equal when both coordinates are. -/
theorem Interval.ext' {x y : Interval} (hs : x.steps = y.steps) (hm : x.semis = y.semis) : x = y := by
  cases x; cases y; simp_all

/-- A letter's index is in `0..6`. -/
theorem Letter.index_bounds (l : Letter) : 0 ≤ l.index ∧ l.index < 7 := by
  cases l <;> simp [Letter.index]

/-- `index` undoes `ofIndex`: the letter at position `n` has index `n mod 7`. -/
theorem Letter.index_ofIndex (n : Int) : (Letter.ofIndex n).index = n % 7 := by
  have h0 := Int.emod_nonneg n (by decide : (7 : Int) ≠ 0)
  have h1 := Int.emod_lt_of_pos n (by decide : (0 : Int) < 7)
  simp only [Letter.ofIndex]
  generalize n % 7 = r at h0 h1 ⊢
  have : r = 0 ∨ r = 1 ∨ r = 2 ∨ r = 3 ∨ r = 4 ∨ r = 5 ∨ r = 6 := by omega
  rcases this with h | h | h | h | h | h | h <;> subst h <;> decide

/-- `ofIndex` undoes `index`: adding whole octaves does not change the letter. -/
theorem Letter.ofIndex_step (l : Letter) (o : Int) : Letter.ofIndex (o * 7 + l.index) = l := by
  have : (o * 7 + l.index) % 7 = l.index := by have := l.index_bounds; omega
  simp only [Letter.ofIndex, this]
  cases l <;> decide

/-- The natural note at a staff position sits at that position. -/
theorem Pitch.step_natural (s : Int) : (Pitch.natural s).step = s := by
  simp only [Pitch.natural, Pitch.step, Letter.index_ofIndex]
  omega

/-- A pitch's staff position determines its letter and octave. -/
theorem Pitch.natural_step (p : Pitch) : Pitch.natural p.step = ⟨p.letter, 0, p.octave⟩ := by
  have := p.letter.index_bounds
  simp only [Pitch.natural, Pitch.step, Letter.ofIndex_step, Pitch.mk.injEq, true_and]
  omega

/-- `transpose` written out: the letter and octave of the natural note `x.steps`
above, and the accidental that makes up the semitones. -/
theorem Pitch.transpose_eq (p : Pitch) (x : Interval) :
    p.transpose x =
      ⟨(Pitch.natural (p.step + x.steps)).letter,
       p.midi + x.semis - (Pitch.natural (p.step + x.steps)).midi,
       (Pitch.natural (p.step + x.steps)).octave⟩ := rfl

/-- Transposing by `x` moves the staff position by `x.steps`. -/
theorem Pitch.step_transpose (p : Pitch) (x : Interval) : (p.transpose x).step = p.step + x.steps :=
  Pitch.step_natural _

/-- Transposing by `x` moves the sound by `x.semis` semitones. -/
theorem Pitch.midi_transpose (p : Pitch) (x : Interval) : (p.transpose x).midi = p.midi + x.semis := by
  simp only [Pitch.transpose_eq, Pitch.midi, Pitch.natural]
  omega

/-- Transposing by `x` moves exactly `x`. -/
theorem Pitch.intervalTo_transpose (p : Pitch) (x : Interval) : p.intervalTo (p.transpose x) = x := by
  simp only [Pitch.intervalTo, Pitch.step_transpose, Pitch.midi_transpose]
  cases x
  simp only [Interval.mk.injEq]
  omega

/-- The interval from `p` to `q` takes `p` to `q`, spelling included. -/
theorem Pitch.transpose_intervalTo (p q : Pitch) : p.transpose (p.intervalTo q) = q := by
  have h : p.step + (p.intervalTo q).steps = q.step := by simp only [Pitch.intervalTo]; omega
  have hm : p.midi + (p.intervalTo q).semis = q.midi := by simp only [Pitch.intervalTo]; omega
  rw [Pitch.transpose_eq, h, hm, Pitch.natural_step]
  cases q with
  | mk l a o =>
    show (⟨l, 12 * (o + 1) + l.semitone + a - (12 * (o + 1) + l.semitone + 0), o⟩ : Pitch) = ⟨l, a, o⟩
    congr 1
    omega

/-- Transposing by `x` then `y` is transposing by `x + y`. -/
theorem Pitch.transpose_add (p : Pitch) (x y : Interval) :
    (p.transpose x).transpose y = p.transpose (x + y) := by
  have he : (p.transpose x).step + y.steps = p.step + (x + y).steps := by
    rw [Pitch.step_transpose, Interval.steps_add]
    omega
  have hm : (p.transpose x).midi + y.semis = p.midi + (x + y).semis := by
    rw [Pitch.midi_transpose, Interval.semis_add]
    omega
  rw [Pitch.transpose_eq (p.transpose x), Pitch.transpose_eq p (x + y), he, hm]

/-- Interval addition is commutative: `M3 + m3 = m3 + M3`. -/
theorem Interval.add_comm (x y : Interval) : x + y = y + x :=
  Interval.ext' (by simp; omega) (by simp; omega)

/-- Interval addition is associative. -/
theorem Interval.add_assoc (x y z : Interval) : x + y + z = x + (y + z) :=
  Interval.ext' (by simp; omega) (by simp; omega)

/-- An interval and its inversion fill an octave. -/
theorem Interval.add_invert (x : Interval) : x.simple + x.invert = P8 := by
  apply Interval.ext' <;> simp [Interval.invert, Interval.sub, Interval.add, Interval.neg, P8] <;> omega

end Theory
