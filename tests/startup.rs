use std::process::Command;

#[test]
fn half_set_s3_keys_exit_with_code_1_and_no_panic() {
    let out = Command::new(env!("CARGO_BIN_EXE_decay"))
        .env_clear()
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .env("S3_ACCESS_KEY", "x")
        .output()
        .expect("the binary should start");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("S3_ACCESS_KEY"), "{stderr}");
    assert!(stderr.contains("S3_SECRET_KEY"), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
}
