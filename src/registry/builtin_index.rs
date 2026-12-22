use std::collections::HashMap;

pub fn claim(seen: &mut HashMap<String, String>, name: &str, file: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("empty command name or alias".to_string());
    }
    if let Some(prev) = seen.get(name) {
        return Err(format!("name `{name}` claimed by {prev} and {file}"));
    }
    seen.insert(name.to_string(), file.to_string());
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    proptest::proptest! {
        #[test]
        fn a_second_claim_of_the_same_name_names_both_files(
            name in "[a-z][a-z0-9-]{0,12}",
            first in "[a-z][a-z0-9./-]{0,24}",
            second in "[a-z][a-z0-9./-]{0,24}",
        ) {
            let mut seen = HashMap::new();
            let first = format!("commands/{first}.toml");
            let second = format!("commands/{second}.toml");
            proptest::prop_assert!(super::claim(&mut seen, &name, &first).is_ok());
            let err = super::claim(&mut seen, &name, &second).unwrap_err();
            proptest::prop_assert!(err.contains(&name), "{err}");
            proptest::prop_assert!(err.contains(&first), "{err}");
            proptest::prop_assert!(err.contains(&second), "{err}");
        }
    }
}
