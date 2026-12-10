\version "2.24.0"

global = {
  \tempo 4 = 120 \time 4/4 \key c \major
}

\score {
  <<
    \new Staff \with { instrumentName = "Piano" } <<
      \global
      \new Voice = "v1" {
        \clef treble
        c'4 d'4 e'4 f'4 |
        g'4 a'4 b'4 c''4
      }
    >>
  >>
  \layout { }
}
