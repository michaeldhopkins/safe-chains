use super::super::types::{BehaviorSpec, PositionalRole, TransferSource};
use crate::engine::facet::Operation;

pub(super) fn describe_behavior(b: &BehaviorSpec) -> String {
    let scope = " within your workspace";
    let summary = match (b.operation, b.positionals) {
        (Operation::Observe, PositionalRole::None) => "Prints its arguments to stdout.".to_string(),
        (Operation::Observe, PositionalRole::PatternThenRead) => {
            format!("Searches its file operands for a pattern{scope}.")
        }
        (Operation::Observe, _) => format!("Reads its file operands to stdout{scope}."),
        (Operation::Destroy, _) => format!("Deletes its file operands{scope}."),
        (Operation::Create, PositionalRole::Transfer) => match b.transfer.as_ref().map(|t| t.source) {
            Some(TransferSource::Relocate) => format!("Moves each source to the destination{scope}."),
            _ => format!("Reads each source and writes the destination{scope}."),
        },
        (Operation::Create, _) => format!("Creates or updates its file operands{scope}."),
        (Operation::Mutate, _) => format!("Edits its file operands in place{scope}."),
        (_, _) => format!("Operates on its file operands{scope}."),
    };
    let mut lines = vec![summary];

    if b.hook.is_some() {
        lines.push("- Flag handling follows the command's own grammar (see examples).".to_string());
    } else {
        let mut standalone: Vec<String> = b.short.iter().map(|&c| format!("-{}", c as char)).collect();
        standalone.extend(b.long.iter().cloned());
        standalone.sort();
        let mut valued: Vec<String> = b.valued_short.iter().map(|&c| format!("-{}", c as char)).collect();
        valued.extend(b.valued_long.iter().cloned());
        valued.sort();
        if !standalone.is_empty() {
            lines.push(format!("- Allowed standalone flags: {}", standalone.join(", ")));
        }
        if !valued.is_empty() {
            lines.push(format!("- Allowed valued flags: {}", valued.join(", ")));
        }
    }

    let mut recursive: Vec<String> = b.unbounded_flags.clone();
    if let Some(t) = &b.transfer {
        recursive.extend(t.recursive_flags.iter().cloned());
    }
    recursive.sort();
    recursive.dedup();
    if !recursive.is_empty() {
        lines.push(format!("- Recurses into directory trees with: {}", recursive.join(", ")));
    }
    if matches!(b.positionals, PositionalRole::Read | PositionalRole::None) && b.hook.is_none() {
        lines.push("- Bare invocation reads stdin".to_string());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::super::super::types::ScaleModel;
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn describe_behavior_lists_every_declared_flag_positively(
            short in prop::collection::vec(prop::sample::select(vec![b'a', b'b', b'v']), 0..3),
            long in prop::collection::vec("--[a-z]{2,6}", 0..3),
        ) {
            let spec = BehaviorSpec {
                operation: Operation::Observe,
                positionals: PositionalRole::Read,
                scale: ScaleModel::Single,
                short: short.clone(),
                valued_short: Vec::new(),
                long: long.clone(),
                valued_long: Vec::new(),
                numeric_shorthand: false,
                unbounded_flags: Vec::new(),
                path_flags: Vec::new(),
                transfer: None,
                hook: None,
            };
            let out = describe_behavior(&spec);
            for s in &short {
                let flag = format!("-{}", *s as char);
                prop_assert!(out.contains(&flag), "{flag} missing from {out}");
            }
            for l in &long {
                prop_assert!(out.contains(l.as_str()), "{l} missing from {out}");
            }
            prop_assert!(!out.contains("denied") && !out.contains("forbidden"));
        }
    }
}
