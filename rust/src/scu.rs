//
// scu.rs
// Dicom-Tools-rs
//
// Implements minimal C-ECHO and C-STORE service class user operations for testing network connectivity.
//
// Thales Matheus Mendonça Santos - November 2025

use anyhow::{bail, ensure, Context, Result};
use dicom::core::{DataElement, PrimitiveValue, Tag, VR};
use dicom::dictionary_std::tags;
use dicom::object::{open_file, InMemDicomObject};
use dicom_ul::association::client::{ClientAssociation, ClientAssociationOptions};
use dicom_ul::pdu::{PDataValue, PDataValueType, Pdu, PresentationContextResultReason};
use std::io::Cursor;
use std::path::Path;

use dicom::encoding::TransferSyntaxIndex;
use dicom::transfer_syntax::TransferSyntaxRegistry;

use crate::models::FindMatch;

// A release or abort is not a successful DIMSE response. Never log raw response PDVs.
fn receive_confirmation(
    association: &mut ClientAssociation,
    pc_id: u8,
    response_field: u16,
    message_id: u16,
) -> Result<()> {
    let ts = TransferSyntaxRegistry
        .get("1.2.840.10008.1.2")
        .context("Missing command transfer syntax")?;
    let mut bytes = Vec::new();
    loop {
        let Pdu::PData { data } = association.receive()? else {
            bail!("Expected a DIMSE command response");
        };
        ensure!(!data.is_empty(), "Empty DIMSE response");
        for pdv in data {
            ensure!(
                pdv.presentation_context_id == pc_id && pdv.value_type == PDataValueType::Command,
                "Unexpected DIMSE response context or data type"
            );
            ensure!(
                bytes.len() + pdv.data.len() <= 65536,
                "Oversized DIMSE response"
            );
            bytes.extend_from_slice(&pdv.data);
            if pdv.is_last {
                let cmd = InMemDicomObject::read_dataset_with_ts(bytes.as_slice(), ts)?;
                ensure!(
                    cmd.element(tags::COMMAND_FIELD)?.to_int::<u16>()? == response_field
                        && cmd
                            .element(tags::MESSAGE_ID_BEING_RESPONDED_TO)?
                            .to_int::<u16>()?
                            == message_id,
                    "Mismatched DIMSE response"
                );
                let status = cmd.element(tags::STATUS)?.to_int::<u16>()?;
                ensure!(status == 0, "DIMSE response status 0x{status:04X}");
                return Ok(());
            }
        }
    }
}

/// Perform a DICOM C-ECHO request against the given AE.
pub fn echo(addr: &str) -> Result<()> {
    println!("Sending C-ECHO");

    let abstract_syntax = "1.2.840.10008.1.1";

    let mut association = ClientAssociationOptions::new()
        .with_abstract_syntax(abstract_syntax)
        .establish(addr)
        .context("Failed to establish association")?;

    let pc_id = association
        .presentation_contexts()
        .iter()
        .find(|pc| pc.reason == PresentationContextResultReason::Acceptance)
        .map(|pc| pc.id)
        .context("No accepted presentation context for Verification")?;

    // Construct C-ECHO-RQ
    // Command set is a tiny DICOM dataset encoded with the negotiated transfer syntax.
    let mut cmd = InMemDicomObject::new_empty();
    cmd.put(DataElement::new(
        Tag(0x0000, 0x0002),
        VR::UI,
        PrimitiveValue::from(abstract_syntax),
    ));
    cmd.put(DataElement::new(
        Tag(0x0000, 0x0100),
        VR::US,
        PrimitiveValue::from(0x0030_u16),
    ));
    cmd.put(DataElement::new(
        Tag(0x0000, 0x0110),
        VR::US,
        PrimitiveValue::from(1_u16),
    ));
    cmd.put(DataElement::new(
        Tag(0x0000, 0x0800),
        VR::US,
        PrimitiveValue::from(0x0101_u16),
    ));

    // Get IVRLE Transfer Syntax
    let ts = TransferSyntaxRegistry
        .get("1.2.840.10008.1.2")
        .context("Implicit VR Little Endian transfer syntax not found")?;

    let mut command_bytes = Vec::new();
    cmd.write_dataset_with_ts(&mut command_bytes, ts)
        .context("Failed to encode command set")?;

    let pdu = Pdu::PData {
        data: vec![PDataValue {
            presentation_context_id: pc_id,
            value_type: PDataValueType::Command,
            is_last: true,
            data: command_bytes,
        }],
    };

    association.send(&pdu).context("Failed to send C-ECHO-RQ")?;

    receive_confirmation(&mut association, pc_id, 0x8030, 1).context("Failed to confirm C-ECHO")?;
    let _ = association.release();
    println!("C-ECHO completed");
    Ok(())
}

/// Perform a minimal C-STORE to push a single object to a remote AE.
pub fn push(addr: &str, file: &Path) -> Result<()> {
    println!("Sending C-STORE");

    let obj = open_file(file).context("Failed to open DICOM file")?;

    let sop_class = obj
        .element(Tag(0x0008, 0x0016))
        .context("Missing SOP Class UID")?
        .to_str()?;
    let sop_instance = obj
        .element(Tag(0x0008, 0x0018))
        .context("Missing SOP Instance UID")?
        .to_str()?;

    let mut association = ClientAssociationOptions::new()
        .with_abstract_syntax(&*sop_class)
        .establish(addr)
        .context("Failed to establish association")?;

    let pc_id = association
        .presentation_contexts()
        .iter()
        .find(|pc| pc.reason == PresentationContextResultReason::Acceptance)
        .map(|pc| pc.id)
        .context("No accepted presentation context for file SOP Class")?;

    // C-STORE-RQ (PS3.7, Table 9.3-1). Include the command group length.
    let cmd = InMemDicomObject::command_from_element_iter([
        DataElement::new(
            tags::AFFECTED_SOP_CLASS_UID,
            VR::UI,
            PrimitiveValue::from(sop_class.to_string()),
        ),
        DataElement::new(
            tags::COMMAND_FIELD,
            VR::US,
            PrimitiveValue::from(0x0001_u16),
        ),
        DataElement::new(tags::MESSAGE_ID, VR::US, PrimitiveValue::from(2_u16)),
        DataElement::new(tags::PRIORITY, VR::US, PrimitiveValue::from(0_u16)),
        DataElement::new(
            tags::COMMAND_DATA_SET_TYPE,
            VR::US,
            PrimitiveValue::from(0_u16),
        ),
        DataElement::new(
            tags::AFFECTED_SOP_INSTANCE_UID,
            VR::UI,
            PrimitiveValue::from(sop_instance.to_string()),
        ),
    ]);

    // Get IVRLE Transfer Syntax for Command Set
    let ts_ivrle = TransferSyntaxRegistry
        .get("1.2.840.10008.1.2")
        .context("Implicit VR Little Endian transfer syntax not found")?;

    let mut command_bytes = Vec::new();
    cmd.write_dataset_with_ts(&mut command_bytes, ts_ivrle)
        .context("Failed to encode command set")?;

    // Encode File Dataset
    let pc = association
        .presentation_contexts()
        .iter()
        .find(|pc| pc.id == pc_id)
        .unwrap();
    let negotiated_ts_uid = &pc.transfer_syntax;
    let ts_negotiated = TransferSyntaxRegistry
        .get(negotiated_ts_uid)
        .context(format!(
            "Negotiated transfer syntax {} not found",
            negotiated_ts_uid
        ))?;

    let mut data_bytes = Vec::new();
    obj.write_dataset_with_ts(&mut data_bytes, ts_negotiated)
        .context("Failed to encode data set")?;

    // Send Command
    association.send(&Pdu::PData {
        data: vec![PDataValue {
            presentation_context_id: pc_id,
            value_type: PDataValueType::Command,
            is_last: true,
            data: command_bytes,
        }],
    })?;

    // Send Data
    association.send(&Pdu::PData {
        data: vec![PDataValue {
            presentation_context_id: pc_id,
            value_type: PDataValueType::Data,
            is_last: true,
            data: data_bytes,
        }],
    })?;

    receive_confirmation(&mut association, pc_id, 0x8001, 2)
        .context("Failed to confirm C-STORE")?;
    let _ = association.release();
    println!("C-STORE completed");
    Ok(())
}

/// Perform a minimal C-FIND against a remote AE and collect pending + final responses.
pub fn find(addr: &str) -> Result<Vec<FindMatch>> {
    println!("Sending C-FIND to {}", addr);
    let abstract_syntax = "1.2.840.10008.5.1.4.1.2.2.1"; // Study Root Query/Retrieve - FIND

    let mut association = ClientAssociationOptions::new()
        .with_abstract_syntax(abstract_syntax)
        .establish(addr)
        .context("Failed to establish association")?;

    let pc = association
        .presentation_contexts()
        .iter()
        .find(|pc| pc.reason == PresentationContextResultReason::Acceptance)
        .context("No accepted presentation context for C-FIND")?;

    let pc_id = pc.id;
    let negotiated_ts = TransferSyntaxRegistry
        .get(&pc.transfer_syntax)
        .context("Negotiated transfer syntax not found")?;
    let ts_cmd = TransferSyntaxRegistry
        .get("1.2.840.10008.1.2")
        .context("Implicit VR Little Endian transfer syntax not found")?;

    // Build C-FIND-RQ command set.
    let mut cmd = InMemDicomObject::new_empty();
    cmd.put(DataElement::new(
        Tag(0x0000, 0x0002),
        VR::UI,
        PrimitiveValue::from(abstract_syntax),
    ));
    cmd.put(DataElement::new(
        Tag(0x0000, 0x0100),
        VR::US,
        PrimitiveValue::from(0x0020_u16),
    ));
    cmd.put(DataElement::new(
        Tag(0x0000, 0x0110),
        VR::US,
        PrimitiveValue::from(1_u16),
    ));
    cmd.put(DataElement::new(
        Tag(0x0000, 0x0700),
        VR::US,
        PrimitiveValue::from(0x0000_u16),
    ));
    cmd.put(DataElement::new(
        Tag(0x0000, 0x0800),
        VR::US,
        PrimitiveValue::from(0x0000_u16),
    ));

    let mut command_bytes = Vec::new();
    cmd.write_dataset_with_ts(&mut command_bytes, ts_cmd)
        .context("Failed to encode command set")?;

    // Minimal identifier dataset (query keys).
    let mut identifier = InMemDicomObject::new_empty();
    identifier.put(DataElement::new(
        Tag(0x0010, 0x0010),
        VR::PN,
        PrimitiveValue::from("*"),
    ));
    identifier.put(DataElement::new(
        Tag(0x0020, 0x000D),
        VR::UI,
        PrimitiveValue::from(""),
    ));

    let mut identifier_bytes = Vec::new();
    identifier
        .write_dataset_with_ts(&mut identifier_bytes, negotiated_ts)
        .context("Failed to encode C-FIND identifier")?;

    // Send command and identifier as separate PDUs.
    association.send(&Pdu::PData {
        data: vec![PDataValue {
            presentation_context_id: pc_id,
            value_type: PDataValueType::Command,
            is_last: true,
            data: command_bytes,
        }],
    })?;
    association.send(&Pdu::PData {
        data: vec![PDataValue {
            presentation_context_id: pc_id,
            value_type: PDataValueType::Data,
            is_last: true,
            data: identifier_bytes,
        }],
    })?;

    let mut results = Vec::new();
    let mut command_buf = Vec::new();
    let mut data_buf = Vec::new();
    let mut awaiting_status: Option<u16> = None;

    loop {
        let pdu = association
            .receive()
            .context("Failed to receive C-FIND response")?;
        match pdu {
            Pdu::PData { data } => {
                for pdv in data {
                    match pdv.value_type {
                        PDataValueType::Command => {
                            command_buf.extend_from_slice(&pdv.data);
                            if pdv.is_last {
                                let cmd_obj = InMemDicomObject::read_dataset_with_ts(
                                    Cursor::new(&command_buf),
                                    ts_cmd,
                                )
                                .context("Failed to decode C-FIND command response")?;
                                let status = cmd_obj
                                    .element(Tag(0x0000, 0x0900))
                                    .context("Missing Status in C-FIND response")?
                                    .to_int::<u16>()
                                    .context("Invalid Status in C-FIND response")?;
                                let dataset_type = cmd_obj
                                    .element(Tag(0x0000, 0x0800))
                                    .ok()
                                    .and_then(|e| e.to_int::<u16>().ok())
                                    .unwrap_or(0x0101);
                                let has_dataset = dataset_type != 0x0101;
                                command_buf.clear();

                                if has_dataset {
                                    awaiting_status = Some(status);
                                } else {
                                    results.push(FindMatch {
                                        status,
                                        patient_name: None,
                                        study_instance_uid: None,
                                    });
                                    if status != 0xFF00 {
                                        let _ = association.release();
                                        return Ok(results);
                                    }
                                }
                            }
                        }
                        PDataValueType::Data => {
                            data_buf.extend_from_slice(&pdv.data);
                            if pdv.is_last {
                                let status = awaiting_status.take().unwrap_or(0x0000);
                                let dataset = InMemDicomObject::read_dataset_with_ts(
                                    Cursor::new(&data_buf),
                                    negotiated_ts,
                                )
                                .context("Failed to decode C-FIND dataset")?;
                                let patient_name = dataset
                                    .element(Tag(0x0010, 0x0010))
                                    .ok()
                                    .and_then(|e| e.to_str().ok())
                                    .map(|s| s.into_owned());
                                let study_uid = dataset
                                    .element(Tag(0x0020, 0x000D))
                                    .ok()
                                    .and_then(|e| e.to_str().ok())
                                    .map(|s| s.into_owned());
                                results.push(FindMatch {
                                    status,
                                    patient_name,
                                    study_instance_uid: study_uid,
                                });
                                data_buf.clear();

                                if status != 0xFF00 {
                                    let _ = association.release();
                                    return Ok(results);
                                }
                            }
                        }
                    }
                }
            }
            Pdu::ReleaseRQ => {
                association.send(&Pdu::ReleaseRP)?;
                break;
            }
            other => {
                println!("Ignoring unexpected PDU during C-FIND: {:?}", other);
            }
        }
    }

    Ok(results)
}
