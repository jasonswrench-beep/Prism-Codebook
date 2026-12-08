//! Reads SPSS files written by other programs, when they are on this computer. Nothing here is committed data:
//! set PRISMCODEBOOK_EXTERNAL_SAV to a folder of .sav files and run `cargo test -p prismcodebook-io -- --ignored`.

#[test]
#[ignore]
fn reads_external_sav_files() {
    let dir = std::env::var("PRISMCODEBOOK_EXTERNAL_SAV").expect("set PRISMCODEBOOK_EXTERNAL_SAV to a folder of .sav files");
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|x| x.to_str()) != Some("sav") {
            continue;
        }
        let t = prismcodebook_io::spss::read(&p).unwrap_or_else(|err| panic!("{}: {}", p.display(), err));
        println!("== {} ({} rows)", p.display(), t.n_rows);
        for c in &t.columns {
            let vals: Vec<String> = (0..t.n_rows.min(8)).map(|r| format!("{:?}", c.data.get(r))).collect();
            println!("{} [{}] level={:?} date={} dec={:?} missing={:?}\n   labels={:?}\n   {}", c.name, c.label, c.level, c.date, c.decimals, c.missing, c.value_labels, vals.join(" | "));
        }
    }
}
