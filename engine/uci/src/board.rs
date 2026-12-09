//! The board as a GUI's position string spells it, kept only to know what a move took.
//!
//! A host that hides information (JieqiArena does) strips the identity from a move that captured
//! a face-down piece, because the capturer was told and the other side was not. JEP still needs
//! to know that a face-down piece was captured, and says so with `:?` (spec 4, section 2.3), so
//! the bridge follows the moves on a board of its own and adds that suffix.

/// Points are `(file, rank)`: file 0 is column `a`, rank 0 is Red's baseline (spec 4).
pub type Point = (usize, usize);

/// Ten rows of nine points, in JPS's letters, with an empty point written as a space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    points: Vec<char>,
}

impl Board {
    /// Reads the board field of a JPS (or of a GUI position, already translated).
    pub fn parse(field: &str) -> Result<Board, String> {
        let rows: Vec<&str> = field.split('/').collect();
        if rows.len() != 10 {
            return Err(format!("a board has 10 rows, not {}", rows.len()));
        }
        let mut points = vec![' '; 90];
        for (index, row) in rows.iter().enumerate() {
            let rank = 9 - index;
            let mut file = 0;
            for letter in row.chars() {
                match letter.to_digit(10) {
                    Some(run) => file += run as usize,
                    None => {
                        if file >= 9 {
                            return Err(format!("row {} has more than 9 points", rank));
                        }
                        points[rank * 9 + file] = letter;
                        file += 1;
                    }
                }
            }
            if file != 9 {
                return Err(format!("row {rank} covers {file} points, not 9"));
            }
        }
        Ok(Board { points })
    }

    /// What stands on a point, or a space when it is empty.
    pub fn at(&self, point: Point) -> char {
        self.points[point.1 * 9 + point.0]
    }

    /// Plays a move and says what it took, so that the caller can tell a face-down piece from a
    /// revealed one. `reveal` is the identity the moving piece turned out to have, if any.
    pub fn apply(&mut self, from: Point, to: Point, reveal: Option<char>) -> char {
        let to_index = to.1 * 9 + to.0;
        let from_index = from.1 * 9 + from.0;
        let captured = std::mem::replace(&mut self.points[to_index], ' ');
        let moving = std::mem::replace(&mut self.points[from_index], ' ');
        self.points[to_index] = reveal.unwrap_or(moving);
        captured
    }
}

/// Whether a piece is still face down.
pub fn is_dark(piece: char) -> bool {
    matches!(piece, 'X' | 'x')
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = "xxxxgxxxx/9/1x5x1/x1x1x1x1x/9/9/X1X1X1X1X/1X5X1/9/XXXXGXXXX";

    #[test]
    fn reads_a_board() {
        let board = Board::parse(START).unwrap();
        assert_eq!(board.at((4, 9)), 'g');
        assert_eq!(board.at((0, 0)), 'X');
        assert!(is_dark(board.at((8, 3))));
        assert_eq!(board.at((4, 5)), ' ');
    }

    #[test]
    fn follows_a_reveal_and_a_capture() {
        let mut board = Board::parse(START).unwrap();
        // Red's Cannon-role piece on h2 goes to e2 and turns out to be a Cannon.
        let taken = board.apply((7, 2), (4, 2), Some('C'));
        assert_eq!(taken, ' ');
        assert_eq!(board.at((4, 2)), 'C');
        assert_eq!(board.at((7, 2)), ' ');
        // Black's Cannon-role piece on b7 takes Red's face-down piece on b0.
        let taken = board.apply((1, 7), (1, 0), Some('c'));
        assert_eq!(taken, 'X');
        assert!(is_dark(taken));
    }

    #[test]
    fn leaves_a_revealed_capture_plain() {
        let mut board = Board::parse(START).unwrap();
        board.apply((7, 2), (4, 2), Some('C'));
        let taken = board.apply((1, 7), (4, 7), Some('c'));
        assert_eq!(taken, ' ');
        assert!(!is_dark(taken));
    }
}
