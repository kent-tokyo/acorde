use super::*;

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct BenchmarkManifest {
    pub(super) schema_version: u32,
    pub(super) corpus_id: String,
    pub(super) corpus_version: String,
    pub(super) license: String,
    pub(super) cases: Vec<BenchmarkManifestCase>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct BenchmarkManifestCase {
    pub(super) name: String,
    pub(super) input: PathBuf,
    pub(super) coverage: Vec<String>,
    pub(super) provenance: String,
    #[serde(default)]
    pub(super) expected: acorde_analysis::BenchmarkExpectation,
}

#[derive(Debug, Serialize)]
pub(super) struct BenchmarkCorpusMetadata {
    pub(super) schema_version: u32,
    pub(super) corpus_id: String,
    pub(super) corpus_version: String,
    pub(super) license: String,
    pub(super) fingerprint: String,
    pub(super) cases: Vec<BenchmarkCorpusCaseMetadata>,
}

#[derive(Debug, Serialize)]
pub(super) struct BenchmarkCorpusCaseMetadata {
    pub(super) name: String,
    pub(super) coverage: Vec<String>,
    pub(super) provenance: String,
}

#[derive(Debug, Serialize)]
pub(super) struct BenchmarkOutput {
    pub(super) corpus: BenchmarkCorpusMetadata,
    pub(super) report: acorde_analysis::BenchmarkSuiteReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) timing: Option<BenchmarkTiming>,
}

#[derive(Debug, Serialize)]
pub(super) struct BenchmarkTiming {
    pub(super) repetitions: usize,
    pub(super) host_os: &'static str,
    pub(super) host_arch: &'static str,
    pub(super) cpu_label: String,
    pub(super) min_us: u128,
    pub(super) median_us: u128,
    pub(super) max_us: u128,
}

pub(super) fn cmd_benchmark(
    manifest: &Path,
    fail_on_mismatch: bool,
    expected_fingerprint: Option<&str>,
    timing_repetitions: Option<usize>,
    cpu_label: Option<&str>,
) -> Result<(), String> {
    let text = std::fs::read_to_string(manifest)
        .map_err(|e| format!("cannot read '{}': {e}", manifest.display()))?;
    let manifest_data: BenchmarkManifest = serde_json::from_str(&text)
        .map_err(|e| format!("invalid benchmark manifest '{}': {e}", manifest.display()))?;
    let base_dir = manifest.parent().unwrap_or_else(|| Path::new("."));
    let fingerprint = benchmark_fingerprint(&manifest_data, base_dir)?;
    let mut scores = Vec::with_capacity(manifest_data.cases.len());
    for case in &manifest_data.cases {
        scores.push(parse_score(&base_dir.join(&case.input))?);
    }
    let cases: Vec<_> = manifest_data
        .cases
        .iter()
        .zip(scores.iter())
        .map(|(case, score)| acorde_analysis::BenchmarkCase {
            name: &case.name,
            score,
            expected: case.expected,
        })
        .collect();
    let report = acorde_analysis::run_benchmark_suite(&cases);
    let timing = match timing_repetitions {
        Some(repetitions) => Some(measure_benchmark(&cases, &report, repetitions, cpu_label)?),
        None => None,
    };
    drop(cases);
    let output = BenchmarkOutput {
        corpus: BenchmarkCorpusMetadata {
            schema_version: manifest_data.schema_version,
            corpus_id: manifest_data.corpus_id,
            corpus_version: manifest_data.corpus_version,
            license: manifest_data.license,
            fingerprint,
            cases: manifest_data
                .cases
                .into_iter()
                .map(|case| BenchmarkCorpusCaseMetadata {
                    name: case.name,
                    coverage: case.coverage,
                    provenance: case.provenance,
                })
                .collect(),
        },
        report,
        timing,
    };
    if let Some(expected) = expected_fingerprint
        && expected != output.corpus.fingerprint
    {
        return Err(format!(
            "benchmark fingerprint mismatch: expected '{expected}', found '{}'",
            output.corpus.fingerprint
        ));
    }
    let failed_case_count = output.report.failed_case_count;
    let json = serde_json::to_string_pretty(&output)
        .map_err(|e| format!("benchmark serialization failed: {e}"))?;
    println!("{json}");
    if fail_on_mismatch && failed_case_count > 0 {
        return Err(format!(
            "benchmark failed: {} of {} case(s) contain mismatches",
            failed_case_count, output.report.case_count
        ));
    }
    Ok(())
}

pub(super) fn measure_benchmark(
    cases: &[acorde_analysis::BenchmarkCase<'_>],
    expected: &acorde_analysis::BenchmarkSuiteReport,
    repetitions: usize,
    cpu_label: Option<&str>,
) -> Result<BenchmarkTiming, String> {
    if repetitions == 0 {
        return Err("--timing-repetitions must be at least 1".to_string());
    }
    let cpu_label = cpu_label
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .ok_or_else(|| "--cpu-label is required with --timing-repetitions".to_string())?;

    // Warm caches without including the result in the reported sample set.
    let warmup = std::hint::black_box(acorde_analysis::run_benchmark_suite(cases));
    if warmup != *expected {
        return Err("analysis benchmark result changed during warm-up".to_string());
    }
    let mut samples_us = Vec::with_capacity(repetitions);
    for _ in 0..repetitions {
        let start = Instant::now();
        let report = std::hint::black_box(acorde_analysis::run_benchmark_suite(cases));
        if report != *expected {
            return Err("analysis benchmark result changed between repetitions".to_string());
        }
        samples_us.push(start.elapsed().as_micros());
    }
    samples_us.sort_unstable();
    let median_us = samples_us[(samples_us.len() - 1) / 2];
    Ok(BenchmarkTiming {
        repetitions,
        host_os: std::env::consts::OS,
        host_arch: std::env::consts::ARCH,
        cpu_label: cpu_label.to_string(),
        min_us: samples_us[0],
        median_us,
        max_us: samples_us[repetitions - 1],
    })
}

pub(super) fn benchmark_fingerprint(
    manifest: &BenchmarkManifest,
    base_dir: &Path,
) -> Result<String, String> {
    let manifest_bytes = serde_json::to_vec(manifest)
        .map_err(|e| format!("benchmark manifest serialization failed: {e}"))?;
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in manifest_bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    for case in &manifest.cases {
        let input_path = base_dir.join(&case.input);
        let bytes = std::fs::read(&input_path)
            .map_err(|e| format!("cannot read '{}': {e}", input_path.display()))?;
        for byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    Ok(format!("fnv1a64-{hash:016x}"))
}

pub(super) fn bytes_fingerprint(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("fnv1a64-{hash:016x}")
}
