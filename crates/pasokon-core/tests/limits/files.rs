use pasokon_core::{ErrorCode, Limits, check_file_size};

#[test]
fn check_file_size_allows_exactly_the_maximum_and_rejects_one_more() {
    let limits = Limits::default();
    assert_eq!(check_file_size(0, &limits), Ok(()));
    assert_eq!(check_file_size(limits.max_file_bytes, &limits), Ok(()));
    let error = check_file_size(limits.max_file_bytes + 1, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::FileTooLarge);

    let small = Limits {
        max_file_bytes: 1,
        ..Limits::default()
    };
    assert_eq!(check_file_size(1, &small), Ok(()));
    assert_eq!(
        check_file_size(2, &small).unwrap_err().code,
        ErrorCode::FileTooLarge
    );
}
