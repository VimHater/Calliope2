\version "2.24.0"

global = {
  \tempo 4 = 90 \time 4/4 \key g \major
}

\score {
  <<
    \new PianoStaff \with { instrumentName = "Piano" } <<
      \new Staff <<
        \global
        \new Voice = "v1" {
          \clef treble
          <g' b' d''>2 <g' c'' e''>2 |
          <fis' a' d''>2 <g' b' d''>2
        }
      >>
      \new Staff <<
        \global
        \new Voice = "v2" {
          \clef bass
          g,2\sustainOn c2\sustainOff\sustainOn |
          d2\sustainOff\sustainOn g,2\sustainOff\sustainOn <>\sustainOff
        }
      >>
    >>
  >>
  \layout { }
}
