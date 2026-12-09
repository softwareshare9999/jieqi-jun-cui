//! The pieces of the UCI front end, kept apart from the process plumbing so that they can be
//! tested on their own: reading a GUI's position string as JPS, following its moves on a board,
//! writing them as outcome codes, and showing the engines' expected score as centipawns.

pub mod board;
pub mod fen;
pub mod movecode;
pub mod score;
