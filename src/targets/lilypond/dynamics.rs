//! `dyn` levels and pedal spans → LilyPond post-events (`docs/targets.md`
//! §5.4). Each mark is `(score time, text)`; the writer attaches it to the
//! first symbol starting at or after that time.

use crate::scoreir::Time;
use crate::targets::notation::Bar;
use crate::targets::perform::{PedalSpan, StepFn};

/// Dynamic mark for a level: `≤ 31 pp`, `≤ 47 p`, `≤ 63 mp`, `≤ 79 mf`,
/// `≤ 95 f`, else `ff`.
pub fn mark(level: u8) -> &'static str {
    match level {
        0..=31 => "\\pp",
        32..=47 => "\\p",
        48..=63 => "\\mp",
        64..=79 => "\\mf",
        80..=95 => "\\f",
        _ => "\\ff",
    }
}

/// Marks for a voice's levels. Call only for a voice that has `dyn` lines
/// (a voice without any prints no dynamics).
///
/// A run of ≥ 3 levels that strictly rise (fall), each at most one bar after
/// the previous, becomes a mark at its start, `\<` (`\>`) there, and a mark
/// at its end; other levels print their mark unless it repeats the last
/// printed one. The one-bar limit keeps a level held for several bars out of
/// the hairpin: 60 at bar 1, then 70, 85, 100 at bars 5–7 prints `mp`, then
/// `mf \<` at bar 5.
pub fn level_marks(levels: &StepFn<u8>, bars: &[Bar]) -> Vec<(Time, String)> {
    let points: Vec<(Time, u8)> =
        std::iter::once((Time::default(), levels.initial)).chain(levels.steps.iter().copied()).collect();

    let mut out: Vec<(Time, String)> = Vec::new();
    let mut last_mark: Option<&str> = None;
    let mut put = |out: &mut Vec<(Time, String)>, at: Time, m: &'static str, force: bool| {
        if force || last_mark != Some(m) {
            out.push((at, m.to_string()));
            last_mark = Some(m);
        }
    };

    let mut i = 0;
    let mut marked_through = None; // index whose mark is already printed
    while i < points.len() {
        let run_end = run_from(&points, i, bars);
        if run_end >= i + 2 {
            let rising = points[i + 1].1 > points[i].1;
            if marked_through != Some(i) {
                put(&mut out, points[i].0, mark(points[i].1), false);
            }
            out.push((points[i].0, if rising { "\\<" } else { "\\>" }.to_string()));
            // The end mark is printed even if equal to the start: it closes
            // the hairpin.
            put(&mut out, points[run_end].0, mark(points[run_end].1), true);
            marked_through = Some(run_end);
            i = run_end; // the end may start the next run
            if run_from(&points, i, bars) < i + 2 {
                i += 1;
            }
        } else {
            if marked_through != Some(i) {
                put(&mut out, points[i].0, mark(points[i].1), false);
            }
            i += 1;
        }
    }
    out
}

/// Last index of the strictly monotone run starting at `i` whose steps are
/// each at most one bar apart.
fn run_from(points: &[(Time, u8)], i: usize, bars: &[Bar]) -> usize {
    let Some(next) = points.get(i + 1) else { return i };
    let rising = next.1 > points[i].1;
    let joins = |j: usize| {
        let (a, b) = (points[j], points[j + 1]);
        b.1 != a.1 && (b.1 > a.1) == rising && close(a.0, b.0, bars)
    };
    let mut j = i;
    while j + 1 < points.len() && joins(j) {
        j += 1;
    }
    j
}

/// `b - a` is at most the full length of the bar holding `a`. A time past
/// the last bar uses the last bar's meter; with no bars, nothing is close.
fn close(a: Time, b: Time, bars: &[Bar]) -> bool {
    bars.iter().rev().find(|bar| bar.start <= a).is_some_and(|bar| b - a <= bar.full_len())
}

/// `\sustainOn` at each down, `\sustainOff` at each up; a re-pedal gives
/// off then on at one time.
pub fn pedal_marks(spans: &[PedalSpan]) -> Vec<(Time, String)> {
    let mut v: Vec<(Time, bool)> = spans.iter().flat_map(|s| [(s.down, true), (s.up, false)]).collect();
    v.sort(); // at equal time, off (false) first
    v.into_iter()
        .map(|(at, on)| (at, if on { "\\sustainOn" } else { "\\sustainOff" }.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(n: u64, d: u64) -> Time {
        Time::new(n, d)
    }

    /// 4/4 bars covering @0 to @8.
    fn bars44() -> Vec<Bar> {
        (0..8).map(|n| Bar { number: n + 1, start: t(n.into(), 1), len: t(1, 1), meter: (4, 4) }).collect()
    }

    fn marks(initial: u8, steps: &[(Time, u8)]) -> Vec<(Time, String)> {
        level_marks(&StepFn { initial, steps: steps.to_vec() }, &bars44())
    }

    fn texts(v: &[(Time, String)]) -> Vec<&str> {
        v.iter().map(|(_, s)| s.as_str()).collect()
    }

    #[test]
    fn single_levels() {
        assert_eq!(marks(60, &[]), [(t(0, 1), "\\mp".to_string())]);
        // 70 then 75: both mf, printed once; 30: pp
        assert_eq!(texts(&marks(70, &[(t(1, 1), 75), (t(2, 1), 30)])), ["\\mf", "\\pp"]);
    }

    #[test]
    fn crescendo_then_single() {
        // 05_ensemble: 60, 80, 100, then 64.
        let m = marks(60, &[(t(1, 2), 80), (t(3, 4), 100), (t(3, 2), 64)]);
        assert_eq!(
            m,
            [
                (t(0, 1), "\\mp".into()),
                (t(0, 1), "\\<".into()),
                (t(3, 4), "\\ff".into()),
                (t(3, 2), "\\mf".into()),
            ]
        );
    }

    #[test]
    fn crescendo_then_diminuendo() {
        let m = marks(40, &[(t(1, 1), 60), (t(2, 1), 90), (t(3, 1), 60), (t(4, 1), 30)]);
        assert_eq!(texts(&m), ["\\p", "\\<", "\\f", "\\>", "\\pp"]);
        assert_eq!(m[3].0, t(2, 1));
    }

    #[test]
    fn two_steps_are_not_a_hairpin() {
        assert_eq!(texts(&marks(40, &[(t(1, 1), 90)])), ["\\p", "\\f"]);
    }

    #[test]
    fn held_level_is_not_part_of_the_hairpin() {
        // 60 held for 4 bars, then 70, 85, 100 a bar apart.
        let m = marks(60, &[(t(4, 1), 70), (t(5, 1), 85), (t(6, 1), 100)]);
        assert_eq!(
            m,
            [
                (t(0, 1), "\\mp".into()),
                (t(4, 1), "\\mf".into()),
                (t(4, 1), "\\<".into()),
                (t(6, 1), "\\ff".into()),
            ]
        );
        // Steps more than a bar apart: no hairpin at all.
        assert_eq!(texts(&marks(40, &[(t(2, 1), 60), (t(4, 1), 90)])), ["\\p", "\\mp", "\\f"]);
    }

    #[test]
    fn pedal() {
        let spans = [PedalSpan { down: t(0, 1), up: t(1, 2) }, PedalSpan { down: t(1, 2), up: t(1, 1) }];
        assert_eq!(
            pedal_marks(&spans),
            [
                (t(0, 1), "\\sustainOn".into()),
                (t(1, 2), "\\sustainOff".into()),
                (t(1, 2), "\\sustainOn".into()),
                (t(1, 1), "\\sustainOff".into()),
            ]
        );
    }
}
