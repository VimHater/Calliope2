//! Named instruments (`docs/targets.md` §3.1): name → General MIDI program →
//! Sonatina Symphonic Orchestra `.sfz` patch.
//!
//! The Score IR does not check instrument names; targets do, via [`lookup`].

use super::TargetError;
use crate::scoreir::Instrument;

/// One entry of the instrument table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InstrumentInfo {
    pub name: &'static str,
    /// General MIDI program, 0-based.
    pub gm: u8,
    /// Patch path relative to the SSO root.
    pub sfz: &'static str,
}

const fn info(name: &'static str, gm: u8, sfz: &'static str) -> InstrumentInfo {
    InstrumentInfo { name, gm, sfz }
}

/// Every named instrument. Names are case-sensitive.
pub const TABLE: [InstrumentInfo; 16] = [
    info("Piano", 0, "Grand Piano/Grand Piano.sfz"),
    info("Harpsichord", 6, "Harpsichord/Harpsichord Full.sfz"),
    info("Harp", 46, "Concert Harp.sfz"),
    info("Violin", 40, "Strings - Performance/Violin Solo 1 Sustain.sfz"),
    info("Viola", 41, "Strings - Performance/Viola Solo Sustain.sfz"),
    info("Cello", 42, "Strings - Performance/Cello Solo Sustain.sfz"),
    info("Contrabass", 43, "Strings - Performance/Bass Solo Sustain.sfz"),
    info("Strings", 48, "Strings - Performance/All Strings Sustain.sfz"),
    info("Trumpet", 56, "Brass - Performance/Trumpet Solo Sustain.sfz"),
    info("Trombone", 57, "Brass - Performance/Tenor Trombone Solo Sustain.sfz"),
    info("Horn", 60, "Brass - Performance/Horn Solo Sustain.sfz"),
    info("Tuba", 58, "Brass - Performance/Tuba Sustain.sfz"),
    info("Flute", 73, "Woodwinds - Performance/Flute Solo 1 Sustain.sfz"),
    info("Oboe", 68, "Woodwinds - Performance/Oboe Solo Sustain.sfz"),
    info("Clarinet", 71, "Woodwinds - Performance/Clarinet Solo Sustain.sfz"),
    info("Bassoon", 70, "Woodwinds - Performance/Bassoon Solo Sustain.sfz"),
];

/// Instrument used by a voice with no `instr` line (until its first one).
pub const DEFAULT: &str = "Piano";

pub fn lookup(name: &str) -> Option<&'static InstrumentInfo> {
    TABLE.iter().find(|i| i.name == name)
}

/// General MIDI program for `i`: `None` for `drums` (channel 10 has no
/// program) and for `sfz` (a custom patch has no GM equivalent).
pub fn gm_program(i: &Instrument) -> Result<Option<u8>, TargetError> {
    match i {
        Instrument::Named(name) => lookup(name)
            .map(|info| Some(info.gm))
            .ok_or_else(|| TargetError::UnknownInstrument(name.clone())),
        Instrument::Gm(n) => Ok(Some(*n)),
        Instrument::Sfz(_) | Instrument::Drums => Ok(None),
    }
}
