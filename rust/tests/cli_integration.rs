//
// cli_integration.rs
// Dicom-Tools-rs
//
// Light end-to-end smoke tests for the CLI commands.
//
// Thales Matheus Mendonça Santos - November 2025

mod support;

use assert_cmd::cargo::cargo_bin_cmd;
use predicates::str::contains;
use support::write_secondary_capture;
use tempfile::tempdir;

fn assert_no_identifiers(result: &assert_cmd::assert::Assert) {
    let output = result.get_output();
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        for private_value in [
            "CLI^Patient",
            "SC123",
            "20240101",
            "1.2.840.10008.",
            "1.2.826.0.1.",
            ".dcm",
        ] {
            assert!(
                !text.contains(private_value),
                "unexpected identifier in CLI output"
            );
        }
    }
}

#[test]
fn cli_info_redacts_identifiers_even_in_verbose_mode() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("cli_info.dcm");
    write_secondary_capture(&path, "CLI^Patient");

    for verbose in [false, true] {
        let mut cmd = cargo_bin_cmd!("dicom-tools");
        cmd.arg("info").arg(&path);
        if verbose {
            cmd.arg("--verbose");
        }
        let result = cmd
            .assert()
            .success()
            .stdout(contains("Name: <redacted>"))
            .stdout(contains("ID:   <redacted>"))
            .stdout(contains("Dimensions: 2 x 2"));
        assert_no_identifiers(&result);
        if verbose {
            result.stdout(contains("(0010,0010) PN"));
        }
    }
}

#[test]
fn cli_info_json_preserves_the_metadata_export() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("export.dcm");
    write_secondary_capture(&path, "CLI^Patient");

    let result = cargo_bin_cmd!("dicom-tools")
        .arg("info")
        .arg(path)
        .arg("--json")
        .assert()
        .success();
    let report: serde_json::Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
    assert_eq!(report["basic"]["patient_name"], "CLI^Patient");
    assert_eq!(report["detailed"]["patient"]["ID"], "SC123");
}

#[test]
fn cli_histogram_rejects_zero_bins() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("cli_hist.dcm");
    write_secondary_capture(&path, "CLI^Histogram");

    cargo_bin_cmd!("dicom-tools")
        .args(["histogram", path.to_str().unwrap(), "--bins", "0"])
        .assert()
        .failure();
}

#[test]
fn cli_stats_prints_total_pixels() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("cli_stats.dcm");
    write_secondary_capture(&path, "CLI^Stats");

    cargo_bin_cmd!("dicom-tools")
        .args(["stats", path.to_str().unwrap()])
        .assert()
        .success()
        .stdout(contains("Total Pixels"));
}

#[test]
fn cli_validate_accepts_minimal_file() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("cli_validate.dcm");
    write_secondary_capture(&path, "CLI^Patient");

    let result = cargo_bin_cmd!("dicom-tools")
        .args(["validate", path.to_str().unwrap()])
        .assert()
        .success()
        .stdout(contains("Result: VALID"));
    assert_no_identifiers(&result);
}

#[test]
fn cli_transcode_creates_output_file() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("cli_transcode.dcm");
    write_secondary_capture(&path, "CLI^Patient");
    let output = dir.path().join("cli_transcoded.dcm");

    let result = cargo_bin_cmd!("dicom-tools")
        .args([
            "transcode",
            path.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--transfer-syntax",
            "implicit-vr-little-endian",
        ])
        .assert()
        .success()
        .stdout(contains("Transcoded to ImplicitVRLittleEndian"));
    assert_no_identifiers(&result);

    assert!(output.exists(), "transcoded file missing");
}

#[test]
fn cli_anonymize_changes_patient_name() {
    use dicom::core::Tag;
    use dicom::object::open_file;

    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("cli_anon.dcm");
    write_secondary_capture(&path, "CLI^Anon");
    let output = dir.path().join("cli_anon_out.dcm");

    cargo_bin_cmd!("dicom-tools")
        .args([
            "anonymize",
            path.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
        ])
        .assert()
        .success();

    let obj = open_file(&output).expect("open anon output");
    let name = obj.element(Tag(0x0010, 0x0010)).unwrap().to_str().unwrap();
    assert_ne!(name, "CLI^Anon");
}
