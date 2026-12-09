//! The engines' expected score as the GUIs want it.
//!
//! JEP reports `ev`, the expected score of the side to move with a win counting 1 and a draw ½;
//! the GUIs show UCI's centipawns, the logit of the same number on a 400 scale (spec 7,
//! section 6).

const EPSILON: f64 = 1e-4;

/// Centipawns for an expected score: `400 · ln(ev / (1 − ev))`.
pub fn centipawns(ev: f64) -> i64 {
    let ev = ev.clamp(EPSILON, 1.0 - EPSILON);
    (400.0 * (ev / (1.0 - ev)).ln()).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_an_even_score_to_zero() {
        assert_eq!(centipawns(0.5), 0);
    }

    #[test]
    fn converts_the_engines_examples() {
        // The baseline's first move at depth 2: 0.4908, a touch worse than even.
        assert_eq!(centipawns(0.4908), -15);
        // 0.6297 is the score spec 7 prints for `b2b9=S:?`.
        assert_eq!(centipawns(0.6297), 212);
    }

    #[test]
    fn keeps_a_decided_position_inside_the_scale() {
        assert!(centipawns(1.0) < 4000);
        assert!(centipawns(0.0) > -4000);
    }
}
