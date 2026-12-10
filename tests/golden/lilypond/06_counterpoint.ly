\version "2.24.0"

global = {
  \tempo 4 = 100 \time 2/4 \key c \major
  s1*1/2 \time 3/4
}

\score {
  <<
    \new Staff \with { instrumentName = "Upper" } <<
      \global
      \new Voice = "v1" {
        \clef treble
        g'4 a'4 |
        e'4 f'4 g'4
      }
    >>
    \new Staff \with { instrumentName = "Lower" } <<
      \global
      \new Voice = "v2" {
        \clef treble
        c'4 d'4 |
        c'4 d'4 e'4
      }
    >>
  >>
  \layout { }
}
