//! The FEN dialects the Jieqi GUIs send, read into the position string the engines speak
//! (jieqi-standard, spec 3: JPS).
//!
//! The GUIs write the board with the letters of Xiangqi programs (`KABNRCP`, lowercase for
//! Black) and a face-down piece as `X`/`x`. JPS writes the same board with `GAEHRCS`, so the
//! board is translated letter by letter and the rest of the fields are read as they come:
//! whichever order the GUI puts them in, the side, the pool tokens and the two counters are
//! recognized by their shape.

/// The identities a pool holds, in the order JPS writes them.
pub const IDENTITIES: [char; 6] = ['A', 'E', 'H', 'R', 'C', 'S'];

/// A position read from a GUI's FEN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    /// The board field, already in JPS letters.
    pub board: String,
    /// 0 when Red is to move, 1 when Black.
    pub turn: usize,
    /// Each side's pool: how many of each identity in [`IDENTITIES`] are still unknown.
    pub pools: [[u8; 6]; 2],
    /// Moves since the last capture or reveal (rule 8.3), 0 to 120.
    pub limit: u32,
    /// The round (回合), from 1.
    pub round: u32,
}

impl Position {
    /// The pool field of one side, as JPS writes it.
    pub fn pool(&self, side: usize) -> String {
        let mut text = String::new();
        for (i, &identity) in IDENTITIES.iter().enumerate() {
            let count = self.pools[side][i];
            if count > 0 {
                let letter = if side == 0 { identity } else { identity.to_ascii_lowercase() };
                text.push(letter);
                text.push_str(&count.to_string());
            }
        }
        if text.is_empty() {
            text.push('-');
        }
        text
    }

    /// The position as a JPS without a layout: what a host may send an engine that is playing.
    pub fn jps(&self) -> String {
        format!(
            "{} {} {} {} {} {}",
            self.board,
            if self.turn == 0 { 'r' } else { 'b' },
            self.pool(0),
            self.pool(1),
            self.limit,
            self.round
        )
    }

    /// Takes one identity out of a side's pool, for a reveal or a capture the holder was told.
    pub fn remove_from_pool(&mut self, side: usize, identity: char) {
        if let Some(i) = IDENTITIES.iter().position(|&c| c == identity) {
            self.pools[side][i] = self.pools[side][i].saturating_sub(1);
        }
    }
}

/// Reads a GUI position string. The board is required; a missing side is Red, and missing
/// counters are 0 and 1.
pub fn parse(fen: &str) -> Result<Position, String> {
    let mut tokens = fen.split_whitespace();
    let board = tokens.next().ok_or("the position is empty")?;
    let board = board_jps(board)?;
    let mut position = Position { board, turn: 0, pools: [[0; 6]; 2], limit: 0, round: 1 };
    let (mut side, mut limit, mut round): (Option<usize>, Option<u32>, Option<u32>) =
        (None, None, None);
    for token in tokens {
        if token.eq_ignore_ascii_case("moves") {
            break;
        }
        match token {
            "-" => {}
            "w" | "W" | "r" | "R" => side = Some(0),
            "b" | "B" => side = Some(1),
            _ if token.chars().all(|c| c.is_ascii_digit()) => {
                let number = token.parse().map_err(|_| format!("\"{token}\" is not a number"))?;
                if limit.is_none() {
                    limit = Some(number);
                } else if round.is_none() {
                    round = Some(number);
                }
            }
            _ if is_pool(token) => add_pool(&mut position.pools, token)?,
            _ => {}
        }
    }
    if let Some(side) = side {
        position.turn = side;
    }
    if let Some(limit) = limit {
        position.limit = limit.min(120);
    }
    if let Some(round) = round {
        position.round = round.max(1);
    }
    Ok(position)
}

/// Whether a token is a pool: one or more identity letters each followed by its count.
fn is_pool(token: &str) -> bool {
    let mut chars = token.chars().peekable();
    let mut pairs = 0;
    while let Some(letter) = chars.next() {
        if !letter.is_ascii_alphabetic() {
            return false;
        }
        let mut digits = 0;
        while chars.peek().is_some_and(char::is_ascii_digit) {
            chars.next();
            digits += 1;
        }
        if digits == 0 {
            return false;
        }
        pairs += 1;
    }
    pairs > 0
}

fn add_pool(pools: &mut [[u8; 6]; 2], token: &str) -> Result<(), String> {
    let mut chars = token.chars().peekable();
    while let Some(letter) = chars.next() {
        let mut count = String::new();
        while chars.peek().is_some_and(char::is_ascii_digit) {
            count.push(chars.next().unwrap());
        }
        let side = usize::from(letter.is_ascii_lowercase());
        let Some(identity) = pool_identity(letter) else {
            // A General is never hidden; a GUI that lists one says nothing about the pool.
            continue;
        };
        let count: u32 = count.parse().map_err(|_| format!("\"{token}\" is not a pool"))?;
        let index = IDENTITIES.iter().position(|&c| c == identity).unwrap();
        let total = u32::from(pools[side][index]) + count;
        pools[side][index] = total.min(9) as u8;
    }
    Ok(())
}

/// The JPS identity a pool letter stands for.
fn pool_identity(letter: char) -> Option<char> {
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

/// A board letter in JPS's spelling.
fn board_piece(letter: char) -> Option<char> {
    let upper = letter.is_ascii_uppercase();
    let piece = match letter.to_ascii_uppercase() {
        'K' => 'G',
        'A' => 'A',
        'B' => 'E',
        'N' => 'H',
        'R' => 'R',
        'C' => 'C',
        'P' => 'S',
        'X' => 'X',
        'G' | 'E' | 'H' | 'S' => letter.to_ascii_uppercase(),
        _ => return None,
    };
    Some(if upper { piece } else { piece.to_ascii_lowercase() })
}

fn board_jps(text: &str) -> Result<String, String> {
    let rows: Vec<&str> = text.split('/').collect();
    if rows.len() != 10 {
        return Err(format!("a Jieqi board has 10 rows, not {}", rows.len()));
    }
    let mut board = String::with_capacity(text.len());
    for (index, row) in rows.iter().enumerate() {
        let mut width = 0;
        for letter in row.chars() {
            if let Some(digit) = letter.to_digit(10) {
                if digit == 0 {
                    return Err(format!("\"{letter}\" is not a run of empty points"));
                }
                width += digit;
                board.push(letter);
                continue;
            }
            let Some(piece) = board_piece(letter) else {
                return Err(format!("\"{letter}\" is not a piece"));
            };
            width += 1;
            board.push(piece);
        }
        if width != 9 {
            return Err(format!("row {} covers {width} points, not 9", 9 - index));
        }
        if index != rows.len() - 1 {
            board.push('/');
        }
    }
    Ok(board)
}

#[cfg(test)]
mod tests {
    use super::*;

    const JIEQIBOX: &str = "xxxxkxxxx/9/1x5x1/x1x1x1x1x/9/9/X1X1X1X1X/1X5X1/9/XXXXKXXXX w A2B2N2R2C2P5a2b2n2r2c2p5 - 0 1";
    const PF: &str = "xxxxkxxxx/9/1x5x1/x1x1x1x1x/9/9/X1X1X1X1X/1X5X1/9/XXXXKXXXX w K2A2B2N2R2C2P5k2a2b2n2r2c2p5 - - 0 1";
    const OLD: &str = "xxxxkxxxx/9/1x5x1/x1x1x1x1x/9/9/X1X1X1X1X/1X5X1/9/XXXXKXXXX A2B2N2R2C2P5a2b2n2r2c2p5 w - - 0 1";
    const JPS: &str = "xxxxgxxxx/9/1x5x1/x1x1x1x1x/9/9/X1X1X1X1X/1X5X1/9/XXXXGXXXX r A2E2H2R2C2S5 a2e2h2r2c2s5 0 1";

    #[test]
    fn reads_every_gui_layout_as_the_same_position() {
        let expected = Position {
            board: JPS.split(' ').next().unwrap().to_string(),
            turn: 0,
            pools: [[2, 2, 2, 2, 2, 5], [2, 2, 2, 2, 2, 5]],
            limit: 0,
            round: 1,
        };
        assert_eq!(parse(JIEQIBOX).unwrap(), expected);
        assert_eq!(parse(PF).unwrap(), expected);
        assert_eq!(parse(OLD).unwrap(), expected);
        assert_eq!(parse(JPS).unwrap(), expected);
    }

    #[test]
    fn writes_the_start_back_as_jps() {
        assert_eq!(parse(JIEQIBOX).unwrap().jps(), JPS);
    }

    #[test]
    fn reads_the_moves_tail_and_the_counters() {
        let position = parse(
            "xxxxkxxxx/9/1x5x1/x1x1x1x1x/9/9/X1X1X1X1X/1X5X1/9/XXXXKXXXX b A2B2N2R2C1P5a2b2n2r2c2p5 - 4 7 moves h2e2C",
        )
        .unwrap();
        assert_eq!(position.turn, 1);
        assert_eq!(position.limit, 4);
        assert_eq!(position.round, 7);
        assert_eq!(position.pool(0), "A2E2H2R2C1S5");
    }

    #[test]
    fn refuses_a_broken_board() {
        assert!(parse("xxxxkxxxx/9/1x5x1 w - - 0 1").is_err());
        assert!(
            parse("xxxxkxxxx/9/1x5x1/x1x1x1x1x/9/9/X1X1X1X1X/1X5X1/9/XXXXKXXXY w - - 0 1").is_err()
        );
        assert!(
            parse("xxxxkxxxxx/9/1x5x1/x1x1x1x1x/9/9/X1X1X1X1X/1X5X1/9/XXXXKXXXX w - - 0 1")
                .is_err()
        );
    }

    #[test]
    fn takes_a_reveal_out_of_a_pool() {
        let mut position = parse(JPS).unwrap();
        position.remove_from_pool(0, 'C');
        assert_eq!(position.pool(0), "A2E2H2R2C1S5");
        position.remove_from_pool(0, 'C');
        position.remove_from_pool(0, 'C');
        assert_eq!(position.pool(0), "A2E2H2R2S5");
    }
}
