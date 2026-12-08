//! Writes the synthetic round-trip project (`tests/fixtures/roundtrip.csv` with a recipe of awkward cases) and every
//! export format into a folder, so other programs can read the files back:
//!
//!     cargo run -p prismcodebook-api --example round_trip_files -- <empty folder>
//!
//! The folder then holds `study/` (the project) and `out/` with clean.csv, clean.dictionary.json, clean.sav,
//! clean.dta, clean.xlsx, clean.rds, dictionary.csv and recipe.R. The round-trip test builds the same files.

use prismcodebook_api::round_trip;
use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("give an empty folder"));
    let out = round_trip::write_all(&dir).unwrap_or_else(|e| panic!("{}", e));
    println!("{}", out.display());
}
