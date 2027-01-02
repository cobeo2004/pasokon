#[tokio::test]
async fn script_engine_self_check_needs_no_service_or_bridge() {
    assert!(pasokon::codemode::self_check().await);
}
