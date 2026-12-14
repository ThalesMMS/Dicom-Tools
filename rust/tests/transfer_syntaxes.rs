//
// transfer_syntaxes.rs
// Dicom-Tools-rs
//
// Attempts to exercise newer transfer syntaxes (JPEG-LS, HTJ2K, JPEG-XL) via dicom-pixeldata.
// When codecs are unavailable, the tests assert that errors clearly surface unsupported syntaxes.
//
// Thales Matheus Mendonça Santos - November 2025

mod support;

use anyhow::Result;
use dicom::object::open_file;
use dicom::pixeldata::PixelDecoder;
use dicom_tools::stats;
use tempfile::tempdir;

// DICOM PS3.6, Table A-1.
const HTJ2K_LOSSLESS_UID: &str = "1.2.840.10008.1.2.4.201";
const JPEG_XL_LOSSLESS_UID: &str = "1.2.840.10008.1.2.4.110";

#[test]
fn jpeg_ls_sample_attempts_decode() -> Result<()> {
    let Some(path) = fetch_test_file("pydicom/MR_small_jpeg_ls_lossless.dcm") else {
        return Ok(());
    };
    decode_or_assert_unsupported(&path)?;
    Ok(())
}

#[test]
fn jpeg2000_reversible_sample_attempts_decode() -> Result<()> {
    let Some(path) = fetch_test_file("pydicom/MR_small_jp2klossless.dcm") else {
        return Ok(());
    };
    decode_or_assert_unsupported(&path)?;
    Ok(())
}

#[test]
fn htj2k_and_jpegxl_report_clear_errors() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("codec.dcm");
    support::write_secondary_capture(&path, "Test^Codec");
    let mut obj = open_file(&path)?;

    // Start with complete image attributes. The writer cannot serialize unknown syntaxes.
    for uid in [HTJ2K_LOSSLESS_UID, JPEG_XL_LOSSLESS_UID] {
        obj.meta_mut().transfer_syntax = uid.into();
        let err = obj.decode_pixel_data().expect_err("codec unavailable");
        assert_error_mentions_unsupported(&err);
        assert!(
            err.to_string().contains(uid),
            "wrong transfer syntax: {err}"
        );
    }

    Ok(())
}

fn fetch_test_file(name: &str) -> Option<std::path::PathBuf> {
    match dicom_test_files::path(name) {
        Ok(path) => Some(path),
        Err(err) => {
            eprintln!("Skipping {name} because it could not be fetched: {err:?}");
            None
        }
    }
}

fn decode_or_assert_unsupported(path: &std::path::Path) -> Result<()> {
    let obj = open_file(path)?;
    match obj.decode_pixel_data() {
        Ok(decoded) => {
            let stats = stats::pixel_statistics_from_decoded(&decoded)?;
            assert!(stats.total_pixels > 0);
        }
        Err(err) => assert_error_mentions_unsupported(&err),
    }
    Ok(())
}

fn assert_error_mentions_unsupported(err: &dicom::pixeldata::Error) {
    let msg = err.to_string().to_lowercase();
    assert!(
        msg.contains("unsupported")
            || msg.contains("unknown transfer syntax")
            || msg.contains("decoder"),
        "unexpected codec error message: {msg}"
    );
}
