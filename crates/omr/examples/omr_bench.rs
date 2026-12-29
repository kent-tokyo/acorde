//! Measure page analysis against reference scores.
//!
//! Usage: `omr_bench <pages-dir> <reference-dir> <id>...`
//! Pages are `<pages-dir>/<id>-<n>.png`, references `<reference-dir>/score_file_<id>.mscz`.

#![allow(clippy::print_stdout)]

use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [pages, references, ids @ ..] = args.as_slice() else {
        return Err("usage: omr_bench <pages-dir> <reference-dir> <id>...".into());
    };
    let mut page_files: Vec<_> = std::fs::read_dir(pages)?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|entry| entry.path())
        .collect();
    page_files.sort();
    let (mut exact, mut close, mut total, mut pages_total, mut pages_empty) = (0, 0, 0, 0, 0);
    for id in ids {
        let bytes = std::fs::read(Path::new(references).join(format!("score_file_{id}.mscz")))?;
        let truth = acorde_io::parse_mscz(&bytes)?;
        let parts = truth.parts.iter().map(|p| p.staves.len()).sum::<usize>();
        let measures = truth
            .parts
            .first()
            .and_then(|p| p.staves.first())
            .map_or(0, |s| s.measures.len());
        let prefix = format!("{id}-");
        let mut found = 0;
        let mut shapes = Vec::new();
        for file in &page_files {
            let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.starts_with(&prefix) {
                continue;
            }
            let layout = acorde_omr::page::analyze_page(&std::fs::read(file)?)?;
            pages_total += 1;
            pages_empty += usize::from(layout.systems.is_empty());
            found += layout
                .systems
                .iter()
                .map(|s| s.measure_count())
                .sum::<usize>();
            let staves: Vec<String> = layout
                .systems
                .iter()
                .map(|s| s.staves.len().to_string())
                .collect();
            shapes.push(format!("{}@{:.1}", staves.join(""), layout.skew_degrees));
        }
        total += 1;
        exact += usize::from(found == measures);
        close += usize::from(found.abs_diff(measures) * 20 <= measures);
        println!(
            "{id}\tstaves {parts}\tmeasures {found}/{measures}\t{}",
            shapes.join(" ")
        );
    }
    println!(
        "measures exact {exact}/{total}, within 5% {close}/{total}, pages without staff {pages_empty}/{pages_total}"
    );
    Ok(())
}
