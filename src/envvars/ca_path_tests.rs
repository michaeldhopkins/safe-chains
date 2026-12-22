use proptest::prelude::*;

use super::{ca_or_verify_bool_verdict, ca_path_verdict};

proptest! {
    #[test]
    fn non_system_or_traversing_ca_paths_are_refused(
        prefix in prop::sample::select(vec![
            ".", "./certs", "/tmp", "/var/tmp", "/private/tmp", "~/certs", "/etc/ssl/private", "/etc", "/Users/someone",
        ]),
        file in "[A-Za-z0-9._-]{1,16}",
    ) {
        let path = format!("{prefix}/{file}.pem");
        prop_assert!(!ca_path_verdict(&path, false).is_allowed(), "{path}");
        let joined = format!("/etc/ssl/certs:{path}");
        prop_assert!(!ca_path_verdict(&joined, true).is_allowed(), "{joined}");
        let escape = format!("/etc/ssl/certs/../../{file}.pem");
        prop_assert!(!ca_path_verdict(&escape, false).is_allowed(), "{escape}");
    }

    #[test]
    fn system_ca_paths_and_lists_are_allowed(
        dir in prop::sample::select(vec![
            "/etc/ssl/certs",
            "/etc/pki/tls/certs",
            "/etc/pki/ca-trust/extracted/pem",
            "/usr/share/ca-certificates/mozilla",
        ]),
        file in "[A-Za-z0-9._-]{1,16}",
    ) {
        let full = format!("{dir}/{file}.crt");
        prop_assert!(ca_path_verdict(&full, false).is_allowed(), "{full}");
        let list = format!("{dir}:/etc/ssl/certs");
        prop_assert!(ca_path_verdict(&list, true).is_allowed(), "{list}");
    }

    #[test]
    fn conda_ssl_verify_accepts_system_paths_and_truthy_booleans_and_refuses_others(
        truthy in prop::sample::select(vec!["true", "TRUE", "1", "yes", "on"]),
        falsy in prop::sample::select(vec!["false", "FALSE", "0", "no", "off", "./ca.pem", "/tmp/ca.pem"]),
    ) {
        prop_assert!(ca_or_verify_bool_verdict(truthy).is_allowed(), "{truthy}");
        prop_assert!(!ca_or_verify_bool_verdict(falsy).is_allowed(), "{falsy}");
    }
}
