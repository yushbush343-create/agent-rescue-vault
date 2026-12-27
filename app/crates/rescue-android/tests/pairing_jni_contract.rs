//! Source-level JNI contract. Runtime Android picker/input remains a device
//! acceptance gate; host tests cannot invoke an Android Activity.
const SOURCE: &str = include_str!("../src/ui/accessible.rs");
const MANIFEST: &str = include_str!("../Cargo.toml");
fn callback(name: &str) -> &str {
    let start = SOURCE
        .find(&format!(
            "fn Java_dev_agentrescue_mobile_RescueActivity_{name}"
        ))
        .unwrap();
    let previous = &SOURCE[..start];
    assert!(previous.ends_with("#[cfg(feature = \"relay-pairing-client\")]\n    #[unsafe(no_mangle)]\n    pub extern \"system\" "));
    let end = SOURCE[start..]
        .find(".resolve::<jni::errors::ThrowRuntimeExAndDefault>();")
        .unwrap();
    &SOURCE[start..start + end]
}
#[test]
fn dedicated_pairing_callbacks_validate_exact_stage_and_owner_before_copy() {
    for (name, stage) in [
        (
            "nativeImportedRelayEnrollment",
            "pairing_metadata_request()",
        ),
        (
            "nativeSubmitRelayFingerprint",
            "pairing_fingerprint_request()",
        ),
        ("nativeSubmitRelayCode", "pairing_code_request()"),
    ] {
        let source = callback(name);
        assert!(source.contains("JByteArray"));
        let stage_pos = source.find(stage).unwrap();
        let owner_pos = source.find("owns_activity").unwrap();
        let copy_pos = source.find("read_pairing_array").unwrap();
        assert!(stage_pos < copy_pos && owner_pos < copy_pos);
        assert!(source.contains("s.id == session"));
        assert!(source.contains("Some(request)"));
        assert!(!source.contains("try_to_string"));
        assert!(!source.contains("nativeAction"));
        assert!(!source.contains(".send()"));
    }
}
#[test]
fn dedicated_code_copy_is_owned_zeroized_and_bounded() {
    let source = callback("nativeSubmitRelayCode");
    assert!(source.contains("read_pairing_array(env, &code, 32, 32)"));
    assert!(source.contains("PairingCode::from_owned_bytes"));
    let source = callback("nativeSubmitRelayFingerprint");
    assert!(source.contains("read_pairing_array(env, &fingerprint, 64, 64)"));
    let helper = SOURCE
        .split("fn read_pairing_array(")
        .nth(1)
        .unwrap()
        .split("#[cfg(feature")
        .next()
        .unwrap();
    assert!(helper.contains("Zeroizing"));
    assert!(helper.find("contains(&len)").unwrap() < helper.find("get_region").unwrap());
    assert!(MANIFEST.contains("relay-pairing-client = [\"relay-catalog-client\", \"rescue-core/relay-pairing-client\", \"dep:zeroize\"]"));
}

#[test]
fn pairing_generic_action_never_copies_java_string_and_picker_resume_checks_exact_token() {
    let action = SOURCE
        .split("fn Java_dev_agentrescue_mobile_RescueActivity_nativeAction")
        .nth(1)
        .unwrap()
        .split("fn Java_dev_agentrescue_mobile_RescueActivity_nativeFetchPublicRemote")
        .next()
        .unwrap();
    assert!(action.find("owns_activity").unwrap() < action.find("try_to_string").unwrap());
    assert!(action.contains("pairing_action_without_value"));
    assert!(action.contains("String::new()"));
    assert!(action.contains("try_borrow_mut"));
    let resume = SOURCE
        .split("fn Java_dev_agentrescue_mobile_RescueActivity_nativeResume")
        .nth(1)
        .unwrap()
        .split("fn Java_dev_agentrescue_mobile_RescueActivity_nativeDestroy")
        .next()
        .unwrap();
    assert!(resume.contains("jni_sig!(\"(JJ)Z\")"));
    assert!(resume.contains("JValue::Long(session)"));
    assert!(resume.contains("JValue::Long(request)"));
}
#[test]
fn dedicated_callbacks_fail_closed_on_render_or_reentry() {
    for name in [
        "nativeImportedRelayEnrollment",
        "nativeSubmitRelayFingerprint",
        "nativeSubmitRelayCode",
    ] {
        let source = callback(name);
        assert!(source.contains("try_borrow_mut"));
        assert!(source.contains("render_pairing"));
    }
    let helper = SOURCE
        .split("fn render_pairing(")
        .nth(1)
        .unwrap()
        .split("fn render(")
        .next()
        .unwrap();
    assert!(helper.contains("close_profile_edit"));
    assert!(helper.contains("commands.clear()"));
}
