//! Times each stage of reading a large CSV file: `cargo run --release -p prismcodebook-io --example time_read -- <file>`.

use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("give a CSV file");
    let t = Instant::now();
    let bytes = std::fs::read(&path).unwrap();
    println!("read file      {:>8.2} s ({} bytes)", t.elapsed().as_secs_f64(), bytes.len());
    let t = Instant::now();
    let (text, _) = prismcodebook_io::csv::decode(&bytes, None).unwrap();
    println!("decode         {:>8.2} s", t.elapsed().as_secs_f64());
    let t = Instant::now();
    let rows = prismcodebook_io::csv::parse(&text, ',');
    println!("parse          {:>8.2} s ({} records)", t.elapsed().as_secs_f64(), rows.len());
    drop(rows);
    let t = Instant::now();
    let r = prismcodebook_io::csv::read_bytes(&bytes, &prismcodebook_io::csv::CsvOptions::default()).unwrap();
    println!("read_bytes     {:>8.2} s ({} columns)", t.elapsed().as_secs_f64(), r.table.columns.len());
    let t = Instant::now();
    let guesses = prismcodebook_core::table::guess_columns(&r.table);
    println!("guess          {:>8.2} s", t.elapsed().as_secs_f64());
    let t = Instant::now();
    let spec = prismcodebook_core::table::spec_from_guesses(prismcodebook_core::table::SourceFormat::Csv, &guesses);
    let (ds, _) = prismcodebook_core::table::build_dataset(&r.table, &spec, &[]);
    println!("build dataset  {:>8.2} s ({} rows)", t.elapsed().as_secs_f64(), ds.n_rows());
    let t = Instant::now();
    let csv = prismcodebook_core::export::canonical_csv(&ds);
    println!("canonical csv  {:>8.2} s ({} bytes)", t.elapsed().as_secs_f64(), csv.len());
}
