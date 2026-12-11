# The Calliope subset of Lean

`Theory/` is the music-theory library, prototyped in Lean and meant to become
Calliope's standard library **unchanged**. So it uses only what Calliope's term
language has (`../docs/language.md` decision 3, `../docs/grammar.md` §3).
`Proofs/` holds theorems about `Theory/` and may use anything; it is never
ported.

`check-subset.sh` rejects the most common slips in `Theory/` (run it before
committing; it is not a parser, so this list is the real rule).

## Allowed in `Theory/`

- Commands: `def`, `structure` (fields may have defaults), `inductive`,
  `class`, `instance`, `namespace … end`, `open`, `import`, `deriving`.
- Definitions: binders `(x : T)`, equation style (`def f : A -> B | p => e`),
  `where`.
- Terms: application, `fun x => e`, `match … with | p => e`, `let x := e`,
  `if … then … else`, `x.f` and `.ctor` dot notation, anonymous constructors
  `⟨a, b⟩` (the one non-ASCII token), structure literals `{ x := 1 }`, lists
  `[a, b]`, `|>`, `<|`.
- Types: names, application (`List Int`), `->`. Type variables are plain
  lowercase names, implicit (no `{a}` binders).
- Base types: `Int`, `Nat`, `Bool`, `String`, `List`, `Option`, `Prod`.
- Doc comments `/-- … -/`, comments `--` and `/- … -/`.

## Not allowed in `Theory/`

- Proofs and propositions: `theorem`, `by`, `Prop`, `Decidable` instances
  written by hand, `sorry`.
- Dependent types: `Fin n`, `Subtype`, structures whose field types depend on
  other fields, universes (`Type u`), `{a}` / `[C a]` binders.
- `do`, `for`, `return`, mutable variables, `IO`, `#eval` (put checks in
  `Proofs/Examples.lean` as `example … := by decide`).
- `notation`, `macro`, `syntax`, `infix`, attributes (`@[simp]`, …).
- Unicode tokens other than `⟨ ⟩`: write `->`, `=>`, `!=`, `<=`, `>=`, `!`,
  `fun` (not `→`, `↦`, `≠`, `≤`, `≥`, `¬`, `λ`). Unicode is fine inside strings
  and comments.

## Prelude functions `Theory/` relies on

Calliope's prelude must provide these with the same meaning (Lean's):

| Name | Used for |
|---|---|
| `Int` `+ - *`, `/` and `%` (floor division, non-negative remainder for a positive divisor) | pitch and interval arithmetic |
| `Int.toNat`, `toString` on `Int` | names |
| `==`, `<`, `>`, `&&`, `\|\|` | comparisons |
| `List.replicate`, `String.ofList`, `String.join`, `++` on `String` | names |
| classes `Add`, `Neg`, `Sub`, `ToString`, `BEq`, `Repr`, `DecidableEq` (derivable) | operators, printing |

## Layout

```
Theory/Pitch.lean       Letter, PitchClass, Pitch (as in the Score IR)
Theory/Interval.lean    Interval, Quality, names, inversion, transposition
Proofs/Interval.lean    transposition and interval laws
Proofs/Examples.lean    concrete checks (`example … := by decide`)
```

Build and check everything: `lake build` (Lean v4.36.0, no Mathlib).
