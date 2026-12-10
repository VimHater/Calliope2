# Grammar — draft

Status: draft for review · 2026-12-10 · design rationale: [`language.md`](language.md)

The formal grammar of `.cal` source files: the lexer's two modes, the code
grammar (a fixed subset of Lean 4), the notation grammar inside `{| … |}`, the
operator table and the column rules. Section numbers in "(decision n)" refer to
`language.md`.

**Notation used here.** EBNF: `x?` optional, `x*` zero or more, `x+` one or
more, `( … )` grouping, `a | b` alternatives, `'…'` a literal token, `UPPER`
a token class. `sep(x, ',')` is `x (',' x)*`.

---

## 1. Lexer

The lexer has two modes. It starts in **code mode**, switches to **notation
mode** at `{|`, and back at the matching `|}`. Inside notation, `$(` switches to
code mode until the matching `)`; the code there may contain blocks again, so
the lexer keeps a stack of modes. No other lookahead between modes.

Every token records its line and column (both 1-based); the parser's column
rules (§3) read them.

### 1.1 Code mode

| Class | Spelling | Notes |
|---|---|---|
| `IDENT` | an ASCII letter or `_`, then letters, digits, `_`, `'`, `!`, `?` | A name is never "pitch-shaped" (decision 1). |
| keyword | `def structure inductive class instance where namespace end open import fun match with let if then else deriving` | reserved; `do`, `by`, `theorem` and friends are not part of the language |
| `NAT` | `0`, `42`, `1_000` | decimal digits, `_` separators |
| `DECIMAL` | `1.5`, `0.25` | becomes an exact rational, never a float |
| `STRING` | `"…"` | escapes `\\ \" \n \t \u{…}`; no interpolation |
| `DOTNAME` | `.ident` with no space after the dot, where a term may start | Lean's leading-dot constructor: `.major`, `.g` |
| symbols | `( ) [ ] { } , : := => -> | . .. _ @ ⟨ ⟩` and the operators of §4 | longest match first: `:=:` before `:=` before `:` |
| `{\|` | opens a notation block | |
| comments | `-- …` to end of line, `/- … -/` nesting | `/--` doc comments are kept for the formatter |

**ASCII only, with one exception.** Every token is ASCII except Lean's
anonymous-constructor brackets `⟨ ⟩` (U+27E8, U+27E9), which are accepted
explicitly. Other non-ASCII text (UTF-8) is allowed only inside string literals
and comments, so titles and names can be written naturally
(`title := "Für Elise"`); anywhere else it is a lexical error. Lean's
Unicode tokens are written in their ASCII forms, all of which are valid Lean as
well, so a Lean prototype written in ASCII ports unchanged:

| Lean Unicode | Here | Notes |
|---|---|---|
| `→` | `->` | function type |
| `↦` | `=>` | `fun x => e` |
| `λ` | `fun` | |
| `≠` `≤` `≥` | `!=` `<=` `>=` | |
| `¬` | `!` | boolean not |
| `×` | `Prod A B` | pair type |
| `⟨a, b⟩` | `⟨a, b⟩` (accepted as is) or `.mk a b` | anonymous constructor, by expected type, in terms and patterns |
| `∘` | `fun x => f (g x)` | no composition operator |
| `α`, `β` | `a`, `b` | type variables are ASCII names |

### 1.2 Notation mode

Whitespace separates tokens and is otherwise ignored, including newlines.

| Class | Spelling | Notes |
|---|---|---|
| `WORD` | `[a-z]+ '#'* ( '-'? [0-9]+ )?` | a note, a rest (`r`), or a mark keyword (`major`, `gm`); the parser decides (§2.2) |
| `NUM` | `[0-9]+` | tuplet ratios, mark arguments |
| `:` | | starts a duration |
| `DUR` | after `:` only: `[0-9]+ ( '/' [0-9]+ )? '.'*` | `:8`, `:4.`, `:12`, `:3/8` |
| `<` `>` | | chord brackets |
| `~` | | tie |
| `\|` | | barline |
| `/` `[` `]` | | tuplet `3/2[ … ]` |
| `$IDENT` | `$` then a code `IDENT`, with `.ident` continuations | splice of a name: `$motif`, `$Theory.cadence` |
| `$(` | | splice of an expression; code mode until the matching `)` |
| `\NAME` | `\` then letters, or `\<`, `\>` | a mark (§2.4) |
| `.` `=` | | in `\tempo 4. = 60` |
| `STRING` | `"…"` | instrument names: `\instr "Violin"`, `\instr sfz "x.sfz"` |
| `\|}` | | closes the block (longest match: a barline right before it is written `\| \|}`) |
| comments | `-- …` to end of line | as in code mode |

---

## 2. Notation grammar

### 2.1 Blocks

```ebnf
block    = '{|' item* '|}' ;
item     = event | tuplet | splice | mark | '|' ;
event    = ( note | rest | chord ) '~'? ;
note     = PITCH dur? ;
rest     = 'r' dur? ;
chord    = '<' PITCH+ '>' dur? ;
dur      = ':' DUR ;
tuplet   = NUM '/' NUM '[' ( event | tuplet | splice | mark )* ']' ;
splice   = '$' IDENT ( '.' IDENT )* | '$(' term ')' ;
```

- Durations are fractions of a whole note: `:N` is `1/N` (`:4` a quarter,
  `:12` a triplet eighth), `:a/b` is `a/b` (`:3/8` a dotted quarter), and each
  dot adds half of the previous value. Any positive rational is accepted;
  whether it can be engraved is the LilyPond back end's concern.
- A chord's notes take no durations of their own; the chord's `dur` applies to
  all of them.
- Barlines are not allowed inside a tuplet bracket.
- A tie `~` joins the event to the next event of the block, which must have the
  same pitches (checked after parsing, with the pitches resolved).

### 2.2 Pitches

```ebnf
PITCH      = name accidental* octave? ;          (* one WORD, split by the parser *)
name       = 'c' | 'd' | 'e' | 'f' | 'g' | 'a' | 'b'
           | 'do' | 're' | 'mi' | 'fa' | 'sol' | 'la' | 'si' ;
accidental = '#' | 'b' ;
octave     = '-'? [0-9]+ ;
```

A `WORD` is split as: the longest name that is a prefix (`sol` before `s`…),
then accidentals (`#` repeated, or `b` repeated, not both), then the octave.
Anything left over is an error: `ca4` → "`ca4` is not a note (after `c`, only
`#`, `b` or an octave may follow)".

| Word | Reads as |
|---|---|
| `c#4` | C♯4 |
| `bb` | B♭, octave carried |
| `eb5` | E♭5 |
| `b` | B |
| `sib4` | B♭4 (fixed do) |
| `solb` | G♭ |
| `c-1` | C-1 (MIDI 0) |
| `r` | a rest (only the exact word `r`; `re` is D) |

Mixing letter names and syllables in one block is an error (decision 4).

### 2.3 Resolution after parsing

Each block is resolved left to right with two carried values, both scoped to
the block (decision 4):

- **octave**: set by every pitch that has one (inside chords too); used by
  pitches without one.
- **duration**: set by every `note`, `rest` or `chord` that has one; used by
  those without one. Inside a tuplet the carried duration is the *written*
  value (before scaling); it carries in and out of the bracket.

Errors: the block's first event has no duration; some pitches have an octave
and the block's first pitched note has none (or the other way round); a
splice is skipped by both carried values.

The block's type follows from its content (decision 2): no `splice` of a
`Music` value → `Line`; payload `Pitch` if the first pitched note has an
octave, else `PitchClass`.

### 2.4 Marks

```ebnf
mark     = '\' dynamic
         | '\dyn' NUM                                  (* 0..127 *)
         | '\<' | '\>'
         | '\ped' | '\unped'
         | '\instr' ( STRING | 'gm' NUM | 'drums' | 'sfz' STRING )
         | '\tempo' NUM                                (* quarter = NUM *)
         | '\tempo' NUM '.'* '=' NUM                   (* \tempo 4. = 60 *)
         | '\meter' NUM '/' NUM
         | '\key' PITCH-NAME mode ;
dynamic  = 'ppp' | 'pp' | 'p' | 'mp' | 'mf' | 'f' | 'ff' | 'fff' ;
mode     = 'major' | 'minor' ;
```

`PITCH-NAME` is a `WORD` read as a pitch without octave (`d`, `bb`, `fa#`). An
unknown mark name is an error listing the known ones. Meanings: decision 8.

---

## 3. Code grammar

### 3.1 Files and declarations

```ebnf
file       = import* command* ;
import     = 'import' qualname ;
command    = def | structure | inductive | class | instance
           | 'namespace' qualname | 'end' qualname? | 'open' qualname+ ;

def        = 'def' qualname binder* ( ':' type )? defbody ;
defbody    = ':=' term where?
           | ( '|' sep(pattern, ',') '=>' term )+ where? ;   (* equations; needs the ':' type *)
where      = 'where' localdef+ ;
localdef   = IDENT binder* ( ':' type )? defbody ;

binder     = IDENT | '(' IDENT+ ':' type ')' ;

structure  = 'structure' IDENT tparam* 'where' field* deriving? ;
field      = IDENT+ ':' type ( ':=' term )? ;

inductive  = 'inductive' IDENT tparam* 'where' ( '|' IDENT binder* ( ':' type )? )+ deriving? ;
deriving   = 'deriving' sep(IDENT, ',') ;

class      = 'class' IDENT tparam+ 'where' ( IDENT+ ':' type )* ;
instance   = 'instance' IDENT? ':' type ( 'where' localdef* | ':=' term ) ;
tparam     = IDENT | '(' IDENT+ ':' 'Type' ')' ;
qualname   = IDENT ( '.' IDENT )* ;
```

- `def f : A -> B` followed by `| …` arms is Lean's equation form.
- Type parameters in signatures are implicit: an unbound lowercase name in a
  type (`a`, `t`) is a type variable (Lean's auto-bound implicits). There are
  no `{a}` binders, no universes, no `Prop`.
- Top-level order does not matter; definitions may be mutually recursive.

### 3.2 Types

```ebnf
type       = btype ( '->' type )? ;                      (* right-assoc *)
btype      = atype+ ;                                     (* application: Line Pitch *)
atype      = qualname | '(' type ')' ;
```

### 3.3 Terms

```ebnf
term       = 'fun' binder+ '=>' term
           | 'fun' ( '|' sep(pattern, ',') '=>' term )+
           | 'let' IDENT binder* ( ':' type )? ':=' term ( ';' | newline ) term
           | 'if' term 'then' term 'else' term
           | 'match' sep(term, ',') 'with' ( '|' sep(pattern, ',') '=>' term )+
           | opterm ;

opterm     = app ( OP app )* ;                            (* precedence: §4 *)
app        = postfix postfix* ;                           (* juxtaposition; column rule 2 *)
postfix    = atom ( '.' IDENT | '|>.' IDENT )* ;          (* x.f, x |>.f *)
atom       = qualname | DOTNAME | NAT | DECIMAL | STRING | '_'
           | '(' ')' | '(' term ')' | '(' term ':' type ')' | '(' term ',' sep(term, ',') ')'
           | '⟨' sep(term, ',')? '⟩'
           | '[' sep(term, ',')? ']'
           | '{' sep(IDENT ':=' term, ',') '}'
           | '{' term 'with' sep(IDENT ':=' term, ',') '}'
           | block ;

pattern    = IDENT | DOTNAME | '_' | NAT | STRING
           | ( qualname | DOTNAME ) pattern+               (* constructor with arguments: .mk 0 0 *)
           | '⟨' sep(pattern, ',') '⟩' | '(' sep(pattern, ',') ')'
           | '[' sep(pattern, ',')? ']' | pattern '::' pattern ;
```

- `x.f a` resolves `f` in the namespace of `x`'s type (`Line.transpose`), as in
  Lean; this is done by the type checker, not the parser.
- `x |>.f a` is `(x).f a` with the pipe's low precedence:
  `melody |>.transpose M2 |>.retrograde`.
- A block is an atom: `invert {| c4:8 d e |}` passes a block as an argument.

### 3.4 Column rules

Lean has no layout algorithm; it checks token positions locally. We keep five
such checks (decision 3). "Column" is the token's column; "line start" means
the token is the first on its line.

1. **Commands.** A command starts with its keyword in column 1. It ends before
   the next token in column 1. A token in column 1 that is not a command keyword
   (or `|` of an equation, or `where`, or `end`) is an error: "expected a
   declaration". This is how the parser knows where one `def` stops and the next
   begins without `;` or `end`. Consequence: inside a definition, *every*
   continuation line must be indented, including lines of a notation block:

   ```lean
   def violin := {|
     d5:4 g4:8 a b c5 |        -- indented: still part of `violin`
     d:4 g4 g |}
   def bass := {| g2:2. |}     -- column 1: a new definition
   ```

   Writing `d:4 g4 g |}` at column 1 would be reported as "expected a
   declaration" (and the unclosed `{|` as well). Notation blocks otherwise
   ignore columns, so this is the only layout rule they are affected by.
2. **Arguments.** In `app`, a postfix on a later line is an argument only if
   its column is greater than the column where the application started;
   otherwise the application ends there.
3. **Arms.** `|` arms belong to the innermost open `match`, `fun` or equation
   form; parenthesise an inner `match` to close it early.
4. **`let` body.** After `let x := e`, a line start at a column <= the `let`
   ends `e`; the body begins there. `;` ends `e` explicitly.
5. **`where`.** `where` ends the definition's body; its local definitions are
   each at a line start, at one shared column.

Notation blocks ignore columns entirely (§1.2).

---

## 4. Operators

Fixed table; higher binds tighter. Lean's levels are kept where Lean has the
operator, so ported code parses the same way.

| Level | Operators | Assoc | Meaning |
|---|---|---|---|
| max | application, `.f` | left | |
| 75 | `^` | right | power |
| 70 | `*` `/` `%` | left | arithmetic (`/` on rationals is exact) |
| 67 | `::` | right | list cons |
| 65 | `+` `-` `++` | left | arithmetic, list and string append |
| 60 | `:+:` | right | sequence (decision 6) |
| 55 | `:=:` | right | parallel (decision 6) |
| 50 | `==` `!=` `<` `>` `<=` `>=` | none | comparison |
| 35 | `&&` | right | and |
| 30 | `\|\|` | right | or |
| 10 | `\|>` `\|>.` | left | pipe |
| 10 | `<\|` | right | reverse pipe |
| — | prefix `-`, `!` | | negation, not (level 75 / max as in Lean) |

So `a :+: b :=: c :+: d` is `(a :+: b) :=: (c :+: d)`, and
`motif :+: motif |>.transpose M2` transposes the whole sequence.

---

## 5. Examples

```lean
import Theory.Intervals
open Theory

namespace Minuet

/-- The violin line. -/
def violin := {|
  \mp d5:4 g4:8 a b c5 | d:4 g4 g | e5:4 c:8 d e f# | g:4 g4 g |
  \mf 3/2[ c5:8 d c ] b4:4 a | \< b:4 c5:8 b4 a g | a:4 b:8 a f#:4 | \f g:2. |}

def echo (m : Line Pitch) : Line Pitch :=
  let soft := {| \pp $m |}
  m :+: soft

def quality : Interval -> Quality
  | ⟨0, 0⟩ => .perfect
  | ⟨2, 4⟩ => .major
  | _      => .minor

def main : Score := {
  title := "Minuet in G", tempo := 112, meter := 3/4, key := .g .major,
  parts := [ { instrument := "Violin", staves := [violin |>.transpose P8] } ] }

end Minuet
```

---

## 6. Settled questions

1. **Numeric and string literals take their type from context.** `3/4` is a
   `Meter` in `meter := 3/4`, a `Dur` where a duration is expected, and a
   rational in arithmetic; `"Violin"` is an `Instrument` in
   `instrument := "Violin"`. As in Lean, literals are overloaded through type
   classes (`OfNat`, `OfScientific`, and one for strings) and `/` is a class
   method; the expected type picks the instance, defaulting to `Nat`, rational
   and `String`.
2. **ASCII only** (§1.1), except `⟨ ⟩`, accepted explicitly. Other non-ASCII
   only inside strings and comments.
3. **Instrument names are strings**, in code and in marks: `"Violin"`,
   `\instr "Violin"`. They are checked against the instrument table when the
   score is lowered (an unknown name is an error then), so multi-word names need
   no special syntax. `gm 40`, `drums` and `sfz "…"` stay keywords.
4. **`--` comments inside blocks:** `c--1` reads as `c` and a comment. Accepted.
5. **Column rule 1:** see §3.4 for the explanation and example.
