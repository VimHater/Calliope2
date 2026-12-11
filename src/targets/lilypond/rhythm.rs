//! Durations → printable symbols (`docs/targets.md` §5.3).
//!
//! Input: one voice as gap-free [`Piece`]s (sounds and rests) and the bars.
//! Output: [`Tok`]s — symbols with dots and ties, tuplet brackets, barlines.
//!
//! 1. **Cut at barlines.** A sound crossing a barline is split and tied.
//! 2. **Tuplets.** An event whose offset or duration is not dyadic (`1/12`)
//!    goes into a `\tuplet q/p` bracket. The bracket runs from the beat at or
//!    before the event to the beat at or after it, widened beat by beat
//!    (latest start first, then earliest end) until no event crosses its
//!    edges and its events share one odd factor `q`. The bar end counts as a
//!    beat.
//! 3. **Symbols.** Notes: largest symbol with up to two dots that fits;
//!    outside tuplets, a note that starts off the beat is split at the next
//!    beat. Rests (outside tuplets) show the beats: an empty bar is one
//!    [`Tok::BarRest`]; otherwise a rest first fills up to the next beat
//!    with plain values, smallest first, then covers whole beats in aligned
//!    groups (`r2` only on beats 1 or 3 of 4/4), then the part of a beat that
//!    is left. Rests are never dotted except a compound meter's beat.
//!
//! Pure functions over times; no LilyPond syntax except [`Sym::to_ly`].

use crate::scoreir::Time;
use crate::targets::notation::Bar;

/// One printed duration: `1/2^log`, with `dots` dots.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sym {
    /// 0 = whole, 1 = half, 2 = quarter, … [`MAX_LOG`] = 128th.
    pub log: u8,
    /// 0..=2.
    pub dots: u8,
}

/// Shortest symbol: a 128th.
pub const MAX_LOG: u8 = 7;
const MAX_DOTS: u8 = 2;

impl Sym {
    /// Length in whole notes: `(2 - 1/2^dots) / 2^log`.
    pub fn len(self) -> Time {
        let base = Time::new(1, 1 << self.log);
        base * Time::new((1 << (self.dots + 1)) - 1, 1 << self.dots)
    }

    /// LilyPond duration: `4`, `8.`, `2..`.
    pub fn to_ly(self) -> String {
        format!("{}{}", 1u32 << self.log, ".".repeat(usize::from(self.dots)))
    }

    /// The symbol whose length is exactly `len`, if any.
    pub fn exact(len: Time) -> Option<Sym> {
        all_syms().into_iter().find(|s| s.len() == len)
    }
}

/// Every symbol, longest first.
fn all_syms() -> Vec<Sym> {
    let mut v: Vec<Sym> = (0..=MAX_LOG)
        .flat_map(|log| (0..=MAX_DOTS).map(move |dots| Sym { log, dots }))
        .collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.len()));
    v
}

/// One event of a voice: a sound (`what = Some(id)`, the caller's index) or a
/// rest (`None`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Piece {
    pub at: Time,
    pub dur: Time,
    pub what: Option<usize>,
}

/// Output, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    /// One symbol. `at` is its real start in score time; `tie` = the sound
    /// continues into the next symbol of the same `what`.
    Sym { what: Option<usize>, sym: Sym, at: Time, tie: bool },
    /// A rest filling a whole bar of length `len` (LilyPond `R`).
    BarRest { len: Time, at: Time },
    /// `\tuplet q/p {`.
    TupletOpen { q: u64, p: u64 },
    TupletClose,
    /// Barline between two bars (none after the last).
    Bar,
}

/// Why a voice cannot be written.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RhythmError {
    pub at: Time,
    pub reason: String,
}

/// Beat length of a meter: `3/den` for compound meters (`6/8`, `9/8`,
/// `12/8`, …), else `1/den`.
pub fn beat(meter: (u32, u32)) -> Time {
    let (num, den) = meter;
    let den = u64::from(den);
    if num % 3 == 0 && num > 3 && den >= 8 { Time::new(3, den) } else { Time::new(1, den) }
}

/// Lay out `pieces` (gap-free from `@0`) over `bars`, padding with rests to
/// the end of the last bar. Rests are cut at each time in `cuts` (where a
/// dynamic or pedal mark needs a symbol to attach to).
pub fn layout(pieces: &[Piece], bars: &[Bar], cuts: &[Time]) -> Result<Vec<Tok>, RhythmError> {
    let Some(last) = bars.last() else { return Ok(Vec::new()) };
    let total = last.end();

    let mut all = pieces.to_vec();
    let voice_end = all.last().map_or(Time::default(), |p| p.at + p.dur);
    if voice_end < total {
        all.push(Piece { at: voice_end, dur: total - voice_end, what: None });
    }
    let all: Vec<Piece> = all
        .into_iter()
        .flat_map(|p| {
            let end = p.at + p.dur;
            let mut inner: Vec<Time> = match p.what {
                None => cuts.iter().copied().filter(|&c| p.at < c && c < end).collect(),
                Some(_) => Vec::new(),
            };
            inner.sort();
            inner.dedup();
            let edges: Vec<Time> = std::iter::once(p.at).chain(inner).chain(std::iter::once(end)).collect();
            edges.windows(2).map(|w| Piece { at: w[0], dur: w[1] - w[0], what: p.what }).collect::<Vec<_>>()
        })
        .collect();

    let per_bar = cut_at_barlines(&all, bars);
    let mut out = Vec::new();
    for (i, (bar, segs)) in bars.iter().zip(&per_bar).enumerate() {
        if i > 0 {
            out.push(Tok::Bar);
        }
        bar_tokens(bar, segs, &mut out)?;
    }
    Ok(out)
}

/// Round every piece boundary and cut strictly inside `bar` to a multiple of
/// `grid` from the bar's start; pieces that shrink to nothing are dropped.
/// The fallback for a bar whose exact rhythm cannot be written (realized
/// ornaments and generated music can have any length): the result is an
/// approximation, but every length in the bar is then a multiple of `grid`.
pub fn quantize_bar(pieces: &mut Vec<Piece>, cuts: &mut [Time], bar: &Bar, grid: Time) {
    let (start, end) = (bar.start, bar.end());
    let snap = |t: Time| -> Time {
        if t <= start || t >= end {
            return t;
        }
        (start + ((t - start) / grid).round() * grid).min(end)
    };
    let mut out: Vec<Piece> = Vec::with_capacity(pieces.len());
    for p in pieces.iter() {
        let (a, b) = (snap(p.at), snap(p.at + p.dur));
        if b > a {
            out.push(Piece { at: a, dur: b - a, what: p.what });
        }
    }
    // Keep the sequence gap-free: each piece starts where the previous ends.
    for i in 1..out.len() {
        let prev_end = out[i - 1].at + out[i - 1].dur;
        if out[i].at != prev_end {
            let end = out[i].at + out[i].dur;
            out[i].at = prev_end;
            out[i].dur = end - prev_end;
        }
    }
    *pieces = out;
    for c in cuts.iter_mut() {
        *c = snap(*c);
    }
}

// ---- step 1 ---------------------------------------------------------------

/// A piece, or the part of one inside a bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Seg {
    at: Time,
    dur: Time,
    what: Option<usize>,
    /// The sound continues into the next segment (cut at a barline).
    tie: bool,
}

impl Seg {
    fn end(&self) -> Time {
        self.at + self.dur
    }
}

fn cut_at_barlines(pieces: &[Piece], bars: &[Bar]) -> Vec<Vec<Seg>> {
    let mut out = vec![Vec::new(); bars.len()];
    for p in pieces {
        let end = p.at + p.dur;
        let mut s = p.at;
        while s < end {
            let b = bars.partition_point(|bar| bar.end() <= s);
            let e = end.min(bars[b].end());
            out[b].push(Seg { at: s, dur: e - s, what: p.what, tie: p.what.is_some() && e < end });
            s = e;
        }
    }
    out
}

// ---- step 2 ---------------------------------------------------------------

fn is_dyadic(t: Time) -> bool {
    t.denom().is_power_of_two()
}

/// Odd part of the denominator: 3 for `1/12`, 1 for `3/8`.
fn odd_part(t: Time) -> u64 {
    let d = *t.denom();
    d >> d.trailing_zeros()
}

/// A tuplet bracket over `[start, end)` holding segments `first..last`.
#[derive(Clone, Copy, Debug)]
struct Span {
    start: Time,
    end: Time,
    first: usize,
    last: usize,
    q: u64,
}

/// Brackets for the non-dyadic segments of one bar, left to right.
fn find_spans(bar: &Bar, segs: &[Seg]) -> Result<Vec<Span>, RhythmError> {
    let beat = beat(bar.meter);
    let mut spans: Vec<Span> = Vec::new();
    for (i, seg) in segs.iter().enumerate() {
        if spans.last().is_some_and(|s| i < s.last) {
            continue; // already inside a bracket
        }
        let off = seg.at - bar.start;
        if is_dyadic(off) && is_dyadic(seg.dur) {
            continue;
        }
        // Smallest beat-aligned bracket around this segment: start at the
        // beat at or before it (moving earlier if something crosses), end at
        // the beat at or after it (moving later likewise), bar end last.
        let floor = spans.last().map_or(Time::default(), |s| s.end - bar.start);
        let first_beat = (off / beat).floor();
        let first_end = ((seg.end() - bar.start) / beat).ceil();
        let starts = (0..=first_beat.to_integer())
            .rev()
            .map(|k| Time::from_integer(k) * beat)
            .filter(|&s| s >= floor);
        let span = starts
            .flat_map(|s| {
                // Beats from `first_end` on, then the bar end (once).
                let mut ends = Vec::new();
                let mut k = first_end.to_integer();
                loop {
                    let e = Time::from_integer(k) * beat;
                    if e >= bar.len {
                        ends.push(bar.len);
                        break;
                    }
                    ends.push(e);
                    k += 1;
                }
                ends.into_iter().map(move |e| (s, e))
            })
            .find_map(|(s, e)| try_span(segs, bar.start + s, bar.start + e));
        match span {
            Some(span) => spans.push(span),
            None => {
                return Err(RhythmError {
                    at: seg.at,
                    reason: format!(
                        "no tuplet bracket fits the duration {} at this onset \
                         (mixed odd factors, or a tuplet crossing a beat group or barline)",
                        crate::scoreir::print::fmt_time(seg.dur)
                    ),
                });
            }
        }
    }
    Ok(spans)
}

/// `Some` if no segment crosses `start` or `end` and the segments inside
/// share one odd factor.
fn try_span(segs: &[Seg], start: Time, end: Time) -> Option<Span> {
    let mut first = None;
    let mut last = 0;
    let mut q = 1;
    for (i, s) in segs.iter().enumerate() {
        if s.end() <= start || s.at >= end {
            continue;
        }
        if s.at < start || s.end() > end {
            return None; // crosses the bracket edge
        }
        first.get_or_insert(i);
        last = i + 1;
        for x in [s.at - start, s.dur] {
            let o = odd_part(x);
            if o > 1 {
                if q > 1 && q != o {
                    return None; // two different tuplet kinds
                }
                q = o;
            }
        }
    }
    (q > 1).then(|| Span { start, end, first: first.unwrap_or(0), last, q })
}

// ---- step 3 ---------------------------------------------------------------

fn bar_tokens(bar: &Bar, segs: &[Seg], out: &mut Vec<Tok>) -> Result<(), RhythmError> {
    if let [seg] = segs
        && seg.what.is_none()
    {
        out.push(Tok::BarRest { len: bar.len, at: bar.start });
        return Ok(());
    }
    let spans = find_spans(bar, segs)?;
    let beat = beat(bar.meter);
    let mut i = 0;
    let mut next_span = spans.iter().peekable();
    while i < segs.len() {
        if let Some(span) = next_span.next_if(|s| s.first == i) {
            let p = 1u64 << (63 - span.q.leading_zeros()); // largest power of two < q (q odd)
            let scale = Time::new(span.q, p);
            out.push(Tok::TupletOpen { q: span.q, p });
            for seg in &segs[span.first..span.last] {
                let syms = split(seg, (seg.at - span.start) * scale, seg.dur * scale, None)?;
                push_syms(out, seg, &syms, Time::new(p, span.q));
            }
            out.push(Tok::TupletClose);
            i = span.last;
        } else {
            let seg = &segs[i];
            let syms = match seg.what {
                Some(_) => split(seg, seg.at - bar.start, seg.dur, Some(beat))?,
                None => rest_syms(seg, seg.at - bar.start, beat)?,
            };
            push_syms(out, seg, &syms, Time::from_integer(1));
            i += 1;
        }
    }
    Ok(())
}

/// Symbols for one segment of (possibly scaled) length `dur` starting at
/// offset `off`. With `beat`, an off-beat start that crosses the next beat
/// is split there.
fn split(seg: &Seg, off: Time, dur: Time, beat: Option<Time>) -> Result<Vec<Sym>, RhythmError> {
    let mut out = Vec::new();
    let mut rest = dur;
    if let Some(beat) = beat {
        let pos = off / beat;
        if !pos.is_integer() {
            let to_beat = pos.ceil() * beat - off;
            if to_beat < dur {
                greedy(seg, to_beat, &mut out)?;
                rest = dur - to_beat;
            }
        }
    }
    greedy(seg, rest, &mut out)?;
    Ok(out)
}

/// Rest symbols for `seg` at offset `off` in its bar (see the module docs,
/// step 3).
fn rest_syms(seg: &Seg, off: Time, beat: Time) -> Result<Vec<Sym>, RhythmError> {
    let zero = Time::default();
    let end = off + seg.dur;
    let mut out = Vec::new();
    let mut pos = off;

    // 1. Up to the next beat (or the end), smallest values first.
    let to_beat = ((pos / beat).ceil() * beat).min(end);
    aligned(seg, &mut pos, to_beat, |p| p - (p / beat).floor() * beat, &mut out)?;

    // 2. Whole beats: groups of 2^k beats starting at a multiple of 2^k,
    //    printable as one symbol (a dotted one only for a compound beat).
    let compound = Sym::exact(beat).is_some_and(|s| s.dots > 0);
    while end - pos >= beat {
        let k_pos = (pos / beat).to_integer();
        let left = ((end - pos) / beat).floor().to_integer();
        let mut n = 1u64 << (63 - left.leading_zeros()); // largest power of two ≤ left
        let sym = loop {
            let len = beat * Time::from_integer(n);
            if k_pos.is_multiple_of(n)
                && let Some(sym) = Sym::exact(len)
                && (sym.dots == 0 || (compound && sym.dots == 1))
            {
                break Some(sym);
            }
            if n == 1 {
                break None;
            }
            n /= 2;
        };
        match sym {
            Some(sym) => {
                out.push(sym);
                pos += sym.len();
            }
            // A beat that is no single symbol (5/16): plain values.
            None => {
                let to = pos + beat;
                aligned(seg, &mut pos, to, |p| p - (p / beat).floor() * beat, &mut out)?;
            }
        }
    }

    // 3. What is left of the last beat, from its start.
    aligned(seg, &mut pos, end, |p| p - (p / beat).floor() * beat, &mut out)?;
    debug_assert!(pos == end && end - off > zero);
    Ok(out)
}

/// Undotted symbols from `*pos` to `to`: each the largest power of two that
/// fits and that `rel(*pos)` (the offset inside the beat) is a multiple of.
fn aligned(
    seg: &Seg,
    pos: &mut Time,
    to: Time,
    rel: impl Fn(Time) -> Time,
    out: &mut Vec<Sym>,
) -> Result<(), RhythmError> {
    while *pos < to {
        let r = rel(*pos);
        let sym = (0..=MAX_LOG)
            .map(|log| Sym { log, dots: 0 })
            .find(|s| s.len() <= to - *pos && (r / s.len()).is_integer());
        let Some(sym) = sym else {
            return Err(RhythmError {
                at: seg.at,
                reason: format!(
                    "rest {} needs a value shorter than a 128th",
                    crate::scoreir::print::fmt_time(seg.dur)
                ),
            });
        };
        out.push(sym);
        *pos += sym.len();
    }
    Ok(())
}

/// Largest symbols first until `len` is used up.
fn greedy(seg: &Seg, mut len: Time, out: &mut Vec<Sym>) -> Result<(), RhythmError> {
    let syms = all_syms();
    while len > Time::default() {
        let Some(s) = syms.iter().find(|s| s.len() <= len) else {
            return Err(RhythmError {
                at: seg.at,
                reason: format!(
                    "duration {} needs a note shorter than a 128th",
                    crate::scoreir::print::fmt_time(seg.dur)
                ),
            });
        };
        out.push(*s);
        len -= s.len();
    }
    Ok(())
}

/// `syms` of `seg` as tokens; `real` converts printed length back to score
/// time (`p/q` inside a tuplet).
fn push_syms(out: &mut Vec<Tok>, seg: &Seg, syms: &[Sym], real: Time) {
    let mut at = seg.at;
    for (k, &sym) in syms.iter().enumerate() {
        let tie = seg.what.is_some() && (k + 1 < syms.len() || seg.tie);
        out.push(Tok::Sym { what: seg.what, sym, at, tie });
        at += sym.len() * real;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(n: u64, d: u64) -> Time {
        Time::new(n, d)
    }

    fn bars(meter: (u32, u32), n: u32) -> Vec<Bar> {
        let len = Time::new(u64::from(meter.0), u64::from(meter.1));
        (0..n)
            .map(|i| Bar { number: i + 1, start: len * Time::from_integer(u64::from(i)), len, meter })
            .collect()
    }

    /// Pieces from `(dur, sound?)`, laid end to end from @0; sounds get ids
    /// 0, 1, 2, … in order.
    fn pieces(spec: &[(Time, bool)]) -> Vec<Piece> {
        let mut at = Time::default();
        let mut id = 0;
        spec.iter()
            .map(|&(dur, sound)| {
                let what = sound.then(|| {
                    id += 1;
                    id - 1
                });
                let p = Piece { at, dur, what };
                at += dur;
                p
            })
            .collect()
    }

    /// Tokens as LilyPond-like text: `n0:4~ r8 | \tuplet 3/2 { n1:8 }`.
    fn show(toks: &[Tok]) -> String {
        toks.iter()
            .map(|t| match t {
                Tok::Sym { what, sym, tie, .. } => {
                    let w = what.map_or("r".to_string(), |i| format!("n{i}:"));
                    format!("{w}{}{}", sym.to_ly(), if *tie { "~" } else { "" })
                }
                Tok::BarRest { len, .. } => format!("R{}", crate::scoreir::print::fmt_time(*len)),
                Tok::TupletOpen { q, p } => format!("\\tuplet {q}/{p} {{"),
                Tok::TupletClose => "}".into(),
                Tok::Bar => "|".into(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn run(meter: (u32, u32), nbars: u32, spec: &[(Time, bool)]) -> String {
        show(&layout(&pieces(spec), &bars(meter, nbars), &[]).unwrap())
    }

    #[test]
    fn sym_lengths() {
        assert_eq!(Sym { log: 2, dots: 0 }.len(), t(1, 4));
        assert_eq!(Sym { log: 2, dots: 1 }.len(), t(3, 8));
        assert_eq!(Sym { log: 2, dots: 2 }.len(), t(7, 16));
        assert_eq!(Sym { log: 0, dots: 1 }.to_ly(), "1.");
        assert_eq!(Sym::exact(t(3, 8)), Some(Sym { log: 2, dots: 1 }));
        assert_eq!(Sym::exact(t(5, 8)), None);
    }

    #[test]
    fn beats() {
        assert_eq!(beat((4, 4)), t(1, 4));
        assert_eq!(beat((2, 2)), t(1, 2));
        assert_eq!(beat((3, 8)), t(1, 8));
        assert_eq!(beat((6, 8)), t(3, 8));
        assert_eq!(beat((12, 16)), t(3, 16));
    }

    #[test]
    fn worked_example() {
        // targets.md §5.3: triplet, dotted quarter, rest, tie over the barline.
        let s = run(
            (4, 4),
            2,
            &[(t(1, 12), true), (t(1, 12), true), (t(1, 12), true), (t(3, 8), true), (t(1, 8), false), (t(1, 2), true)],
        );
        assert_eq!(s, "\\tuplet 3/2 { n0:8 n1:8 n2:8 } n3:4. r8 n4:4~ | n4:4 r4 r2");
    }

    #[test]
    fn off_beat_note_is_split_at_the_beat() {
        assert_eq!(run((4, 4), 1, &[(t(1, 8), false), (t(1, 4), true), (t(5, 8), false)]), "r8 n0:8~ n0:8 r8 r2");
        // On the beat it may cross beats.
        assert_eq!(run((4, 4), 1, &[(t(1, 4), false), (t(3, 4), true)]), "r4 n0:2.");
        assert_eq!(run((4, 4), 1, &[(t(5, 8), true), (t(3, 8), false)]), "n0:2~ n0:8 r8 r4");
    }

    #[test]
    fn half_note_triplet_needs_two_beats() {
        assert_eq!(
            run((4, 4), 1, &[(t(1, 6), true), (t(1, 6), true), (t(1, 6), true), (t(1, 2), false)]),
            "\\tuplet 3/2 { n0:4 n1:4 n2:4 } r2"
        );
    }

    #[test]
    fn tuplet_bracket_covers_only_the_tuplet() {
        // Quarter-note triplet on beats 2-3, plain quarters around it.
        let q = (t(1, 4), true);
        let tq = (t(1, 6), true);
        assert_eq!(run((4, 4), 1, &[q, tq, tq, tq, q]), "n0:4 \\tuplet 3/2 { n1:4 n2:4 n3:4 } n4:4");
        // Eighth triplet on beat 3.
        let te = (t(1, 12), true);
        assert_eq!(
            run((4, 4), 1, &[(t(1, 2), true), te, te, te, (t(1, 4), false)]),
            "n0:2 \\tuplet 3/2 { n1:8 n2:8 n3:8 } r4"
        );
        // Two triplets in one bar, two brackets.
        assert_eq!(
            run((4, 4), 1, &[te, te, te, (t(1, 2), false), te, te, te]),
            "\\tuplet 3/2 { n0:8 n1:8 n2:8 } r4 r4 \\tuplet 3/2 { n3:8 n4:8 n5:8 }"
        );
        // 3/4: half-note triplet in beats 2-3 is not forced to start on beat 1.
        assert_eq!(
            run((3, 4), 1, &[q, (t(1, 6), true), (t(1, 6), true), (t(1, 6), true)]),
            "n0:4 \\tuplet 3/2 { n1:4 n2:4 n3:4 }"
        );
    }

    #[test]
    fn quintuplet_and_mixed_tuplet() {
        let five = [(t(1, 20), true); 5];
        let mut spec = five.to_vec();
        spec.push((t(3, 4), false));
        assert_eq!(run((4, 4), 1, &spec), "\\tuplet 5/4 { n0:16 n1:16 n2:16 n3:16 n4:16 } r4 r2");
        // Triplet 8th + triplet quarter in one beat.
        assert_eq!(
            run((4, 4), 1, &[(t(1, 12), true), (t(1, 6), true), (t(3, 4), false)]),
            "\\tuplet 3/2 { n0:8 n1:4 } r4 r2"
        );
    }

    #[test]
    fn compound_meter() {
        // 6/8: beats are dotted quarters.
        assert_eq!(run((6, 8), 1, &[(t(3, 8), true), (t(1, 8), true), (t(1, 4), true)]), "n0:4. n1:8 n2:4");
        assert_eq!(run((6, 8), 1, &[(t(1, 8), false), (t(1, 2), true)]), "r8 n0:4~ n0:4 r8");
    }

    #[test]
    fn rests_show_the_beats() {
        let n = |d| (d, true);
        let r = |d| (d, false);
        // 4/4: half rest only on beats 1 or 3.
        assert_eq!(run((4, 4), 1, &[n(t(1, 4)), r(t(3, 4))]), "n0:4 r4 r2");
        assert_eq!(run((4, 4), 1, &[r(t(1, 2)), n(t(1, 2))]), "r2 n0:2");
        assert_eq!(run((4, 4), 1, &[n(t(1, 4)), r(t(1, 2)), n(t(1, 4))]), "n0:4 r4 r4 n1:4");
        assert_eq!(run((4, 4), 1, &[r(t(3, 4)), n(t(1, 4))]), "r2 r4 n0:4");
        // Off the beat: fill to the beat smallest first, then whole beats.
        assert_eq!(run((4, 4), 1, &[n(t(1, 16)), r(t(15, 16))]), "n0:16 r16 r8 r4 r2");
        // Part of a beat left at the end: from the beat's start.
        assert_eq!(run((4, 4), 1, &[r(t(7, 16)), n(t(9, 16))]), "r4 r8 r16 n0:16~ n0:2");
        // 3/4: beats 2-3 as two quarters; beats 1-2 as a half.
        assert_eq!(run((3, 4), 1, &[n(t(1, 4)), r(t(1, 2))]), "n0:4 r4 r4");
        assert_eq!(run((3, 4), 1, &[r(t(1, 2)), n(t(1, 4))]), "r2 n0:4");
        // 6/8: a dotted-quarter rest per beat; inside a beat, eighths.
        assert_eq!(run((6, 8), 1, &[n(t(3, 8)), r(t(3, 8))]), "n0:4. r4.");
        assert_eq!(run((6, 8), 1, &[n(t(1, 8)), r(t(5, 8))]), "n0:8 r8 r8 r4.");
        // 12/8: two beats from beat 1 or 3 as a dotted half.
        assert_eq!(run((12, 8), 1, &[r(t(3, 4)), n(t(3, 4))]), "r2. n0:2.");
        // Empty bars, also when the voice ends early.
        assert_eq!(run((4, 4), 2, &[n(t(1, 1))]), "n0:1 | R1");
        assert_eq!(run((5, 8), 1, &[]), "R5/8");
    }

    #[test]
    fn rests_are_cut_at_mark_times() {
        // A mark on beat 4 of an empty bar: no bar rest, a rest starts there.
        let toks = layout(&pieces(&[(t(1, 1), true)]), &bars((4, 4), 2), &[t(7, 4)]).unwrap();
        assert_eq!(show(&toks), "n0:1 | r2 r4 r4");
        // Cuts inside notes change nothing.
        let toks = layout(&pieces(&[(t(1, 1), true)]), &bars((4, 4), 1), &[t(1, 2)]).unwrap();
        assert_eq!(show(&toks), "n0:1");
    }

    #[test]
    fn quantize_bar_rounds_only_that_bar() {
        // Bar 1 holds 12 notes of 13/384 plus a remainder: not notatable.
        let mut spec: Vec<(Time, bool)> = vec![(t(13, 384), true); 12];
        spec.push((t(1, 1) - t(13, 32), false));
        spec.push((t(1, 3), true)); // bar 2: a triplet half, left alone
        spec.push((t(2, 3), false));
        let mut p = pieces(&spec);
        let b = bars((4, 4), 2);
        assert!(layout(&p, &b, &[]).is_err());
        let mut cuts = [t(1, 100)];
        quantize_bar(&mut p, &mut cuts, &b[0], t(1, 64));
        assert_eq!(cuts, [t(1, 64)]);
        assert!(p.iter().filter(|x| x.at < t(1, 1)).all(|x| (x.dur / t(1, 64)).is_integer()));
        assert_eq!(p.iter().filter(|x| x.at >= t(1, 1)).count(), 2, "bar 2 untouched");
        let s = show(&layout(&p, &b, &[]).unwrap());
        assert!(s.ends_with("| \\tuplet 3/2 { n12:2 r1 }"), "{s}");
    }

    #[test]
    fn padding_and_empty_voice() {
        assert_eq!(run((3, 4), 2, &[]), "R3/4 | R3/4");
        assert_eq!(layout(&[], &[], &[]).unwrap(), []);
    }

    #[test]
    fn tuplet_errors() {
        // A triplet crossing the barline is cut and tied; each bar then gets
        // its own bar-wide bracket.
        let s = run((4, 4), 2, &[(t(5, 6), false), (t(1, 3), true), (t(5, 6), false)]);
        assert_eq!(s, "\\tuplet 3/2 { r1 r4 n0:4~ } | \\tuplet 3/2 { n0:4 r1 r4 }");
        // Triplet and quintuplet in one beat: no bracket fits.
        let e = layout(&pieces(&[(t(1, 12), true), (t(1, 20), true), (t(7, 60), true), (t(3, 4), false)]), &bars((4, 4), 1), &[])
            .unwrap_err();
        assert!(e.reason.contains("tuplet"), "{e:?}");
        // Too short.
        let e = layout(&pieces(&[(t(1, 256), true), (t(255, 256), false)]), &bars((4, 4), 1), &[]).unwrap_err();
        assert!(e.reason.contains("128th"), "{e:?}");
    }

    #[test]
    fn tuplet_token_times_are_real() {
        let toks = layout(&pieces(&[(t(1, 12), true), (t(1, 12), true), (t(1, 12), true), (t(3, 4), false)]), &bars((4, 4), 1), &[])
            .unwrap();
        let ats: Vec<Time> = toks
            .iter()
            .filter_map(|t| match t {
                Tok::Sym { at, .. } => Some(*at),
                _ => None,
            })
            .collect();
        assert_eq!(ats, [t(0, 1), t(1, 12), t(1, 6), t(1, 4), t(1, 2)]); // r4 r2
    }
}
