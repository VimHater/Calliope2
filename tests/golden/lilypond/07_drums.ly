\version "2.24.0"

global = {
  \tempo 4 = 110 \time 4/4 \key c \major
}

\score {
  <<
    \new DrumStaff \with { instrumentName = "Drums" } <<
      \global
      \new DrumVoice = "v1" {
        \voiceOne \drummode {
          closedhihat8 closedhihat8 closedhihat8 closedhihat8 closedhihat8 closedhihat8 closedhihat8 closedhihat8
        }
      }
      \new DrumVoice = "v2" {
        \voiceTwo \drummode {
          bassdrum4 acousticsnare4 bassdrum4 acousticsnare4
        }
      }
    >>
  >>
  \layout { }
}
