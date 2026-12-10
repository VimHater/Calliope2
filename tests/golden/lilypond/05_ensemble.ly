\version "2.24.0"

global = {
  \tempo 4 = 96 \time 3/4 \key e \minor
  s1*3/2 \tempo 4 = 72
}

\score {
  <<
    \new Staff \with { instrumentName = "Violin" } <<
      \global
      \new Voice = "v1" {
        \clef treble
        \tuplet 3/2 { e''8\mp\< fis''8 g''8 } r4 b'4 |
        a'2\ff dis'4 |
        e'2.\mf
      }
    >>
    \new Staff \with { instrumentName = "Bass" } <<
      \global
      \new Voice = "v2" {
        \clef bass
        e,2. |
        b,,2 r4 |
        e,2.
      }
    >>
  >>
  \layout { }
}
