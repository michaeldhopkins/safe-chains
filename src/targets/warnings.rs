use super::HookResponse;

/// Attaches a top-level `systemMessage` warning, optionally wrapping an empty `Defer` response.
pub(super) fn attach_system_message(response: HookResponse, warning: &str, allow_empty: bool) -> HookResponse {
    if response.stdout.trim().is_empty() {
        return if allow_empty {
            HookResponse { stdout: serde_json::json!({ "systemMessage": warning }).to_string(), exit_code: response.exit_code }
        } else {
            response
        };
    }
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&response.stdout) else {
        return response;
    };
    let Some(obj) = val.as_object_mut() else {
        return response;
    };
    obj.insert("systemMessage".to_string(), serde_json::Value::String(warning.to_string()));
    HookResponse { stdout: val.to_string(), exit_code: response.exit_code }
}

/// Attaches a warning into Cursor's top-level `user_message` field when JSON output is present.
pub(super) fn attach_json_user_message(response: HookResponse, warning: &str) -> HookResponse {
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&response.stdout) else {
        return response;
    };
    let Some(obj) = val.as_object_mut() else {
        return response;
    };
    prepend_string_field(obj, "user_message", warning);
    HookResponse { stdout: val.to_string(), exit_code: response.exit_code }
}

/// Prepends `warning` to the configured reason fields only when the serialized decision is in `allowed_decisions`.
pub(super) fn prepend_reason_when_decision(
    response: HookResponse,
    allowed_decisions: &[&str],
    top_field: Option<&str>,
    nested: Option<(&str, &str)>,
    warning: &str,
) -> HookResponse {
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&response.stdout) else {
        return response;
    };
    let current = val
        .get("decision")
        .and_then(serde_json::Value::as_str)
        .or_else(|| val.pointer("/hookSpecificOutput/permissionDecision").and_then(serde_json::Value::as_str));
    if !current.is_some_and(|d| allowed_decisions.contains(&d)) {
        return response;
    }
    let Some(obj) = val.as_object_mut() else {
        return response;
    };
    if let Some(field) = top_field {
        prepend_string_field(obj, field, warning);
    }
    if let Some((parent, key)) = nested
        && let Some(sub) = obj.get_mut(parent).and_then(serde_json::Value::as_object_mut)
    {
        prepend_string_field(sub, key, warning);
    }
    HookResponse { stdout: val.to_string(), exit_code: response.exit_code }
}

fn prepend_string_field(obj: &mut serde_json::Map<String, serde_json::Value>, key: &str, warning: &str) {
    let updated = match obj.get(key).and_then(serde_json::Value::as_str) {
        Some(existing) if !existing.is_empty() => format!("{warning}\n\n{existing}"),
        _ => warning.to_string(),
    };
    obj.insert(key.to_string(), serde_json::Value::String(updated));
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::super::HookFormat;
    use crate::targets::registry;
    use crate::verdict::{SafetyLevel, Verdict};

    fn pointers_of(format: &dyn HookFormat, stdout: &str) -> Vec<Option<serde_json::Value>> {
        let parsed = serde_json::from_str::<serde_json::Value>(stdout).ok();
        std::iter::once(format.decision_pointer())
            .chain(format.extra_decision_pointers().iter().copied())
            .map(|ptr| parsed.as_ref().and_then(|v| v.pointer(ptr)).cloned())
            .collect()
    }

    proptest! {
        #[test]
        fn attach_warning_never_changes_any_targets_decision_or_exit_code(
            warning in ".*\"?allow\"?.*|\n|[^\n]{1,60}",
        ) {
            for target in registry() {
                for format in target.hook_formats() {
                    let samples = [
                        format.render_response(Verdict::Allowed(SafetyLevel::Inert)),
                        format.render_response(Verdict::Allowed(SafetyLevel::SafeWrite)),
                        format.render_response(Verdict::Denied),
                        format.render_context("model context"),
                        format.render_ask("ask reason"),
                        format.render_deny("deny reason"),
                    ];
                    for orig in samples {
                        let before_code = orig.exit_code;
                        let before_ptrs = pointers_of(format, &orig.stdout);
                        let after = format.attach_warning(orig, &warning);
                        prop_assert_eq!(after.exit_code, before_code, "{}: exit code changed", target.name());
                        prop_assert_eq!(pointers_of(format, &after.stdout), before_ptrs, "{}: decision changed", target.name());
                    }
                }
            }
        }
    }
}
