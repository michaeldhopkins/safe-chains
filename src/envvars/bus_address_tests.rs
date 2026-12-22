use proptest::prelude::*;

use super::bus_address_verdict;

proptest! {
    #[test]
    fn a_list_of_unix_sockets_is_allowed_and_one_other_transport_is_not(
        paths in prop::collection::vec("[A-Za-z0-9_.-]{1,24}", 1..=4usize),
        bad_at in 0usize..4,
        bad in prop::sample::select(vec![
            "unixexec:path=/tmp/evil",
            "autolaunch:",
            "tcp:host=127.0.0.1,port=1",
            "systemd:",
            "unix:runtime=yes",
            "unix:dir=/tmp",
            "unix:path=",
            "",
        ]),
    ) {
        let sockets: Vec<String> = paths.iter().map(|p| format!("unix:path=/{p}")).collect();
        let joined = sockets.join(";");
        prop_assert!(bus_address_verdict(&joined).is_allowed(), "{joined}");
        let at = bad_at % sockets.len();
        let mut mixed = sockets;
        mixed[at] = bad.to_string();
        let mixed = mixed.join(";");
        prop_assert!(!bus_address_verdict(&mixed).is_allowed(), "{mixed}");
    }

    #[test]
    fn a_unix_socket_allows_one_of_path_or_abstract_and_an_optional_guid(
        name in "[A-Za-z0-9_.-]{1,16}",
        guid in "[A-Za-z0-9]{0,16}",
        abstract_name in any::<bool>(),
        guid_first in any::<bool>(),
    ) {
        let key = if abstract_name { "abstract" } else { "path" };
        let socket = if guid.is_empty() {
            format!("unix:{key}=/{name}")
        } else if guid_first {
            format!("unix:guid={guid},{key}=/{name}")
        } else {
            format!("unix:{key}=/{name},guid={guid}")
        };
        prop_assert!(bus_address_verdict(&socket).is_allowed(), "{socket}");
        let both = format!("unix:path=/{name},abstract=/{name}");
        prop_assert!(!bus_address_verdict(&both).is_allowed(), "{both}");
        let again = format!("unix:path=/{name},path=/{name}");
        prop_assert!(!bus_address_verdict(&again).is_allowed(), "{again}");
        let extra = format!("unix:{key}=/{name},foo=1");
        prop_assert!(!bus_address_verdict(&extra).is_allowed(), "{extra}");
        let empty_guid = format!("unix:{key}=/{name},guid=");
        prop_assert!(!bus_address_verdict(&empty_guid).is_allowed(), "{empty_guid}");
    }

    #[test]
    fn a_broken_escape_or_a_nul_is_refused(
        name in "[A-Za-z0-9]{1,8}",
        broken in prop::sample::select(vec!["%", "%2", "%zz", "%2G", "%00", "%0", " "]),
    ) {
        let value = format!("unix:path=/{name}{broken}");
        prop_assert!(!bus_address_verdict(&value).is_allowed(), "{value}");
        let dot = format!("unix:path=/{name}%2e");
        prop_assert!(bus_address_verdict(&dot).is_allowed(), "{dot}");
        let nul_in_list = format!("unix:path=/{name};unix:path=/{name}%00");
        prop_assert!(!bus_address_verdict(&nul_in_list).is_allowed(), "{nul_in_list}");
    }

    #[test]
    fn an_encoded_semicolon_is_one_socket_and_a_raw_one_splits(left in "[A-Za-z0-9]{1,12}", right in "[A-Za-z0-9]{1,12}") {
        let encoded = format!("unix:path=/{left}%3b{right}");
        prop_assert!(bus_address_verdict(&encoded).is_allowed(), "{encoded}");
        let upper = format!("unix:path=/{left}%3B{right}");
        prop_assert!(bus_address_verdict(&upper).is_allowed(), "{upper}");
        let raw = format!("unix:path=/{left};unixexec:path=/{right}");
        prop_assert!(!bus_address_verdict(&raw).is_allowed(), "{raw}");
    }

    #[test]
    fn an_empty_address_is_refused(n in 0usize..5) {
        let value = ";".repeat(n);
        prop_assert!(!bus_address_verdict(&value).is_allowed(), "{value:?}");
    }
}
