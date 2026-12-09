//! Moves as the GUIs write them and as JEP writes them (jieqi-standard, spec 4).
//!
//! A GUI sends four points (`h2e2`) and then, when the move turned a piece over or took a
//! face-down one, the identity letter: first the reveal, then the capture, in the case of the
//! piece's side (`h2e2C`, `b7b0cH`). JEP writes the same thing as `from to`, `=X` for the
//! reveal and `:X` or `:?` for the capture, with the identity in the side's uppercase letters
//! (spec 4, section 2).
//!
//! A host is allowed to hide the identity of a face-down piece its side was not told about, and
//! JieqiArena does exactly that: the move arrives as `b7b0c`, with the captured piece's letter
//! gone. JEP still has to be told that a face-down piece was taken, so [`code`] takes whether the
//! move did so, as [`crate::board::Board`] worked it out.

/// A point as `(file, rank)`: file 0 is column `a`, rank 0 is Red's baseline.
pub type Point = (usize, usize);

/// What a move string said beyond its two points.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extensions {
    /// The moving face-down piece's identity, in JEP's letters.
    pub reveal: Option<char>,
    /// The captured face-down piece's identity, when the move string named it.
    pub capture: Option<char>,
    /// Whether the move string marked a capture of a face-down piece without naming it.
    pub capture_unknown: bool,
}

/// A move as the GUI wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    /// Where the piece starts.
    pub from: Point,
    /// Where it goes.
    pub to: Point,
    /// What the move string said it revealed or took.
    pub extensions: Extensions,
}

/// The JEP identity a move code's letter stands for.
pub fn identity(letter: char) -> Option<char> {
    Some(match letter.to_ascii_uppercase() {
        'A' => 'A',
        'B' | 'E' => 'E',
        'N' | 'H' => 'H',
        'R' => 'R',
        'C' => 'C',
        'P' | 'S' => 'S',
        _ => return None,
    })
}

/// Reads a GUI move. `mover_red` gives the case of the identity letters: a reveal is written
/// with the mover's case and a capture with the opponent's.
pub fn parse(mv: &str, mover_red: bool) -> Result<Move, String> {
    let mv = mv.trim();
    if !mv.is_ascii() || mv.len() < 4 {
        return Err(format!("\"{mv}\" is not a move"));
    }
    let (points, rest) = mv.split_at(4);
    let letters: Vec<char> = points.chars().collect();
    let from = point(letters[0], letters[1])?;
    let to = point(letters[2], letters[3])?;

    let mut extensions = Extensions::default();
    let mut tail = rest.chars();
    match tail.next() {
        None => {}
        Some('=') => {
            let letter = tail.next().ok_or_else(|| format!("\"{mv}\" ends in a bare ="))?;
            extensions.reveal = identity(letter);
            if tail.next() == Some(':') {
                read_capture(&mut extensions, tail.next());
            }
        }
        Some(':') => read_capture(&mut extensions, tail.next()),
        Some(letter) => {
            // The GUI's own form: a letter in the mover's case is the reveal, the other case the
            // capture of a face-down piece.
            if letter.is_ascii_uppercase() == mover_red {
                extensions.reveal = identity(letter);
                if let Some(second) = tail.next() {
                    read_capture(&mut extensions, Some(second));
                }
            } else {
                read_capture(&mut extensions, Some(letter));
            }
        }
    }
    Ok(Move { from, to, extensions })
}

fn point(file: char, rank: char) -> Result<Point, String> {
    if !('a'..='i').contains(&file) {
        return Err(format!("there is no column {file}"));
    }
    let Some(rank) = rank.to_digit(10) else {
        return Err(format!("there is no row {rank}"));
    };
    Ok((usize::from(file as u8 - b'a'), rank as usize))
}

fn read_capture(extensions: &mut Extensions, letter: Option<char>) {
    match letter {
        Some('?') => extensions.capture_unknown = true,
        Some(letter) => match identity(letter) {
            Some(identity) => extensions.capture = Some(identity),
            None => extensions.capture_unknown = true,
        },
        None => extensions.capture_unknown = true,
    }
}

/// The outcome code for a move: named for the view when its side made the capture, `:?` when it
/// did not, and left bare when nothing face down was taken.
pub fn code(mv: &Move, mover_is_view: bool, captured_dark: bool) -> String {
    let mut text = String::with_capacity(8);
    text.push(char::from(b'a' + mv.from.0 as u8));
    text.push(char::from(b'0' + mv.from.1 as u8));
    text.push(char::from(b'a' + mv.to.0 as u8));
    text.push(char::from(b'0' + mv.to.1 as u8));
    if let Some(reveal) = mv.extensions.reveal {
        text.push('=');
        text.push(reveal);
    }
    if mv.extensions.capture.is_some() || mv.extensions.capture_unknown || captured_dark {
        text.push(':');
        match (mv.extensions.capture, mover_is_view) {
            (Some(capture), true) => text.push(capture),
            _ => text.push('?'),
        }
    }
    text
}

/// A move read and written in one step, for a host whose moves name every capture they made.
pub fn outcome(
    mv: &str,
    mover_red: bool,
    mover_is_view: bool,
) -> Result<(String, Extensions), String> {
    let parsed = parse(mv, mover_red)?;
    let captured_dark = parsed.extensions.capture.is_some() || parsed.extensions.capture_unknown;
    let text = code(&parsed, mover_is_view, captured_dark);
    Ok((text, parsed.extensions))
}

/// The first four characters of a move code: the decision, without what it revealed.
pub fn strip(mv: &str) -> &str {
    mv.char_indices().nth(4).map_or(mv, |(end, _)| &mv[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_quiet_move() {
        let (code, extensions) = outcome("h2e2", true, true).unwrap();
        assert_eq!(code, "h2e2");
        assert_eq!(extensions, Extensions::default());
    }

    #[test]
    fn reads_a_reveal_in_the_movers_case() {
        let (code, extensions) = outcome("h2e2C", true, true).unwrap();
        assert_eq!(code, "h2e2=C");
        assert_eq!(extensions.reveal, Some('C'));
        let (code, _) = outcome("h7e7c", false, true).unwrap();
        assert_eq!(code, "h7e7=C");
    }

    #[test]
    fn names_a_capture_only_for_the_capturer() {
        let (code, extensions) = outcome("b7b0cH", false, true).unwrap();
        assert_eq!(code, "b7b0=C:H");
        assert_eq!(extensions.capture, Some('H'));
        let (code, _) = outcome("b7b0cH", false, false).unwrap();
        assert_eq!(code, "b7b0=C:?");
    }

    #[test]
    fn reads_a_capture_without_a_reveal() {
        let (code, _) = outcome("c9c0R", false, true).unwrap();
        assert_eq!(code, "c9c0:R");
        let (code, _) = outcome("c9c0R", false, false).unwrap();
        assert_eq!(code, "c9c0:?");
    }

    #[test]
    fn marks_a_capture_whose_identity_the_host_hid() {
        // JieqiArena sends this for the opponent's capture of a face-down piece: the letter is
        // gone, but the board says a face-down piece was taken.
        let parsed = parse("b7b0c", false).unwrap();
        assert_eq!(parsed.extensions.capture, None);
        assert_eq!(code(&parsed, false, true), "b7b0=C:?");
        // The same move over a revealed piece carries no suffix at all.
        assert_eq!(code(&parsed, false, false), "b7b0=C");
    }

    #[test]
    fn reads_both_suffixes() {
        let parsed = parse("b7b0cH", false).unwrap();
        assert_eq!(code(&parsed, true, true), "b7b0=C:H");
        assert_eq!(code(&parsed, false, true), "b7b0=C:?");
    }

    #[test]
    fn accepts_the_jep_spelling_too() {
        let (code, extensions) = outcome("b7b0=C:H", false, false).unwrap();
        assert_eq!(code, "b7b0=C:?");
        assert_eq!(extensions.capture, Some('H'));
        let (code, _) = outcome("h2e2=E", true, true).unwrap();
        assert_eq!(code, "h2e2=E");
    }

    #[test]
    fn reads_the_points() {
        let parsed = parse("h2e2C", true).unwrap();
        assert_eq!(parsed.from, (7, 2));
        assert_eq!(parsed.to, (4, 2));
    }

    #[test]
    fn strips_what_a_move_revealed() {
        assert_eq!(strip("h2e2"), "h2e2");
        assert_eq!(strip("h2e2=C:H"), "h2e2");
        assert_eq!(strip("b2"), "b2");
    }

    #[test]
    fn refuses_a_broken_move() {
        assert!(outcome("h2", true, true).is_err());
        assert!(outcome("j2e2", true, true).is_err());
        assert!(outcome("h2e", true, true).is_err());
    }
}
