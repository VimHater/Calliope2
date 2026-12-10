\version "2.24.0"

global = {
  \tempo 4 = 120 \time 4/4 \key c \major
}

\score {
  <<
    \new Staff \with { instrumentName = "Piano I" } <<
      \global
      \new Voice = "v1" {
        \clef treble
        c'4 d'4 e'4 g'4
      }
    >>
    \new Staff \with { instrumentName = "Piano II" } <<
      \global
      \new Voice = "v2" {
        \clef treble
        g'4 f'4 ees'4 c'4
      }
    >>
  >>
  \layout { }
}
