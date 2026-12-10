\version "2.24.0"

global = {
  \tempo 4 = 80 \time 4/4 \key c \major
}

\score {
  <<
    \new PianoStaff \with { instrumentName = "Piano" } <<
      \new Staff <<
        \global
        \new Voice = "v1" {
          \voiceOne \clef treble
          e'4 f'4 g'4 a'4
        }
        \new Voice = "v3" {
          \voiceTwo
          c'2 c'2
        }
      >>
      \new Staff <<
        \global
        \new Voice = "v2" {
          \clef bass
          c1
        }
      >>
    >>
  >>
  \layout { }
}
