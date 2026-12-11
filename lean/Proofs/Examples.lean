/-
Concrete checks, evaluated by the compiler.
-/
import Theory.Interval

namespace Theory

private def C4 : Pitch := ⟨.c, 0, 4⟩
private def E4 : Pitch := ⟨.e, 0, 4⟩
private def Fb4 : Pitch := ⟨.f, -1, 4⟩
private def Bs3 : Pitch := ⟨.b, 1, 3⟩
private def Ab3 : Pitch := ⟨.a, -1, 3⟩

-- Spelling is kept: E4 and Fb4 sound alike but are different intervals from C4.
example : C4.intervalTo E4 = M3 := by decide
example : C4.intervalTo Fb4 = ⟨3, 4⟩ := by decide
example : (C4.intervalTo Fb4).name = "d4" := by decide
example : Bs3.midi = C4.midi ∧ Bs3.step + 1 = C4.step := by decide

-- Transposition respells: a major third above Ab3 is C4, above E4 is G#4.
example : Ab3.transpose M3 = C4 := by decide
example : (E4.transpose M3).name = "G#4" := by decide
example : (C4.transpose (-P5)).name = "F3" := by decide
example : (C4.transpose A4).name = "F#4" := by decide
example : (C4.transpose d5).name = "Gb4" := by decide

-- Interval arithmetic and names.
example : P5 + P4 = P8 := by decide
example : M3 + m3 = P5 := by decide
example : (M3 + M3).name = "A5" := by decide
example : (P8 + M2).name = "M9" := by decide
example : (-P5).name = "-P5" := by decide
example : (⟨6, 9⟩ : Interval).name = "d7" := by decide
example : (⟨1, 0⟩ : Interval).name = "d2" := by decide
example : (⟨0, 1⟩ : Interval).name = "A1" := by decide

-- Inversion.
example : M3.invert = m6 := by decide
example : P4.invert = P5 := by decide
example : A4.invert = d5 := by decide
example : (M3 + P8).invert = m6 := by decide

end Theory
