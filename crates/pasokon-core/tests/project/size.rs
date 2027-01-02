use pasokon_core::{ErrorCode, Limits, check_project_size};

fn limits() -> Limits {
    Limits::default()
}

#[test]
fn a_project_within_both_limits_passes() {
    let limits = limits();
    assert_eq!(check_project_size(0, 0, false, &limits), Ok(()));
    assert_eq!(
        check_project_size(5_000, 104_857_600, false, &limits),
        Ok(())
    );
    assert_eq!(
        check_project_size(5_000, 104_857_600, true, &limits)
            .unwrap_err()
            .code,
        ErrorCode::SyncTooLarge
    );
}

#[test]
fn too_many_files_reports_both_counts_and_limits() {
    let error = check_project_size(5_001, 2_097_152, false, &limits()).unwrap_err();
    assert_eq!(error.code, ErrorCode::SyncTooLarge);
    assert_eq!(
        error.message,
        "This project has 5001 files and 2 MB. The limit is 5000 files and 100 MB."
    );
}

#[test]
fn too_many_bytes_rounds_up_to_whole_megabytes() {
    let limits = Limits {
        sync_max_files: 10,
        sync_max_bytes: 1_048_576,
        ..Limits::default()
    };
    let error = check_project_size(3, 1_048_577, false, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::SyncTooLarge);
    assert_eq!(
        error.message,
        "This project has 3 files and 2 MB. The limit is 10 files and 1 MB."
    );
    let one = check_project_size(1, 1, false, &limits);
    assert_eq!(one, Ok(()));
    let limits = Limits {
        sync_max_bytes: 1_048_576,
        ..Limits::default()
    };
    assert!(check_project_size(1, 1, false, &limits).is_ok());
}

#[test]
fn the_more_flag_adds_more_than_before_the_numbers() {
    let error = check_project_size(200_000, 220_200_960, true, &limits()).unwrap_err();
    assert_eq!(error.code, ErrorCode::SyncTooLarge);
    assert_eq!(
        error.message,
        "This project has more than 200000 files and 210 MB. The limit is 5000 files and 100 MB."
    );
}

#[test]
fn a_small_custom_limit_still_formats_whole_megabytes() {
    let limits = Limits {
        sync_max_files: 1,
        sync_max_bytes: 1_048_576,
        ..Limits::default()
    };
    let error = check_project_size(2, 1_048_577, true, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::SyncTooLarge);
    assert_eq!(
        error.message,
        "This project has more than 2 files and 2 MB. The limit is 1 files and 1 MB."
    );
}
