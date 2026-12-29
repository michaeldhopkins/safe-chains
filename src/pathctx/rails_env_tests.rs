use super::*;
use proptest::prelude::*;

proptest! {
    #[test]
    fn database_url_denies_both_test_and_general_modes(
        rails_val in proptest::option::of(prop::sample::select(vec!["test", "production", "development", ""])),
        db_val in "[a-zA-Z0-9:/_.-]{0,20}",
        before in any::<bool>(),
    ) {
        let mut env = RailsDbEnv::default();
        if before {
            env.apply("DATABASE_URL", &db_val);
        }
        if let Some(val) = rails_val {
            env.apply("RAILS_ENV", val);
        }
        if !before {
            env.apply("DATABASE_URL", &db_val);
        }
        prop_assert!(!env.is_safe_for(&[], RubySettingsMode::TestOrTestDb));
        prop_assert!(!env.is_safe_for(&[], RubySettingsMode::General));
    }

    #[test]
    fn rails_env_approves_test_mode_only_when_exact_test_and_general_only_when_dev_or_test(
        value in "[a-zA-Z0-9_.-]{0,16}",
        appends in any::<bool>(),
    ) {
        let mut env = RailsDbEnv::default();
        let key = if appends { "RAILS_ENV+" } else { "RAILS_ENV" };
        env.apply(key, &value);
        let expected_test = !appends && value == "test";
        let expected_general = !appends && matches!(value.as_str(), "development" | "test");
        prop_assert_eq!(env.is_safe_for(&[], RubySettingsMode::TestOrTestDb), expected_test);
        prop_assert_eq!(env.is_safe_for(&[], RubySettingsMode::General), expected_general);
    }

    #[test]
    fn plain_word_passes_under_any_unlisted_name_and_metachars_deny(
        name in "[A-Z][A-Z0-9_]{1,14}",
        plain in "[A-Za-z0-9_.:,+@][A-Za-z0-9_.:,+@-]{0,12}",
        bad_char in prop::sample::select(vec![' ', ';', '$', '`', '~', '\'', '"', '|', '&']),
    ) {
        prop_assume!(!matches!(name.as_str(), "RAILS_ENV" | "RACK_ENV" | "DATABASE_URL" | "TEST" | "SPEC" | "TESTOPTS" | "SPEC_OPTS" | "N"));
        prop_assume!(!is_db_client_var(&name));
        prop_assume!(crate::envvars::shape_of(&name).is_none());
        prop_assume!(!plain.contains(".."));
        prop_assert!(setting_is_safe(&name, &plain, RubySettingsMode::TestOrTestDb), "{name}={plain}");
        let with_bad = format!("{plain}{bad_char}x");
        prop_assert!(!setting_is_safe(&name, &with_bad, RubySettingsMode::TestOrTestDb), "{name}={with_bad}");
        let dash_lead = format!("-{plain}");
        prop_assert!(!setting_is_safe(&name, &dash_lead, RubySettingsMode::TestOrTestDb), "{name}={dash_lead}");
        let abs_path = format!("/{plain}");
        prop_assert!(!setting_is_safe(&name, &abs_path, RubySettingsMode::TestOrTestDb), "{name}={abs_path}");
    }

    #[test]
    fn testopts_accepts_only_listed_verbose_seed_and_name_flags(
        seed in "[0-9]{1,6}",
        name in "[A-Za-z0-9_]{1,12}",
        slashed in any::<bool>(),
        bad_flag in prop::sample::select(vec!["-r/tmp/e", "-I/tmp", "-e1", "--require /tmp/e", "-n /tmp/evil.rb", "; id"]),
    ) {
        let filter = if slashed { format!("/{name}/") } else { name };
        let good = format!("-v --seed={seed} -n {filter}");
        prop_assert!(setting_is_safe("TESTOPTS", &good, RubySettingsMode::TestOrTestDb), "{good}");
        let bad = format!("{good} {bad_flag}");
        prop_assert!(!setting_is_safe("TESTOPTS", &bad, RubySettingsMode::TestOrTestDb), "{bad}");
    }

    #[test]
    fn nested_guards_restore_outer_state_on_drop(
        outer_val in prop::sample::select(vec!["test", "production"]),
        inner_val in prop::sample::select(vec!["test", "production"]),
    ) {
        let _outer = enter_assignments([("RAILS_ENV", outer_val)]);
        prop_assert_eq!(settings_are_safe(&[], RubySettingsMode::TestOrTestDb), outer_val == "test");
        {
            let _inner = enter_assignments([("RAILS_ENV", inner_val)]);
            prop_assert_eq!(
                settings_are_safe(&[], RubySettingsMode::TestOrTestDb),
                outer_val == "test" && inner_val == "test"
            );
        }
        prop_assert_eq!(settings_are_safe(&[], RubySettingsMode::TestOrTestDb), outer_val == "test");
    }
}

#[test]
fn inherited_env_rules_refuse_non_local_rails_env_and_database_url_in_both_modes() {
    assert!(!inherited_env_is_dangerous(RubySettingsMode::TestOrTestDb, |_| None));
    assert!(!inherited_env_is_dangerous(RubySettingsMode::TestOrTestDb, |k| (k == "RAILS_ENV").then(|| "test".to_string())));
    assert!(inherited_env_is_dangerous(RubySettingsMode::TestOrTestDb, |k| (k == "RAILS_ENV").then(|| "production".to_string())));
    assert!(inherited_env_is_dangerous(RubySettingsMode::TestOrTestDb, |k| (k == "RAILS_ENV").then(|| "development".to_string())));
    assert!(!inherited_env_is_dangerous(RubySettingsMode::General, |k| (k == "RAILS_ENV").then(|| "development".to_string())));
    assert!(!inherited_env_is_dangerous(RubySettingsMode::General, |k| (k == "RAILS_ENV").then(|| "test".to_string())));
    assert!(inherited_env_is_dangerous(RubySettingsMode::General, |k| (k == "RAILS_ENV").then(|| "production".to_string())));
    assert!(inherited_env_is_dangerous(RubySettingsMode::General, |k| (k == "RACK_ENV").then(|| "staging".to_string())));
    assert!(inherited_env_is_dangerous(RubySettingsMode::TestOrTestDb, |k| (k == "DATABASE_URL").then(|| "postgres://prod".to_string())));
    assert!(inherited_env_is_dangerous(RubySettingsMode::General, |k| (k == "DATABASE_URL").then(|| "postgres://dev".to_string())));
    assert!(inherited_env_is_dangerous(RubySettingsMode::General, |k| (k == "RAKEOPT").then(|| "-f/tmp/x".to_string())));
    for host_var in DB_HOST_VARS {
        assert!(!inherited_env_is_dangerous(RubySettingsMode::General, |k| (k == *host_var).then(|| "localhost".to_string())));
        assert!(!inherited_env_is_dangerous(RubySettingsMode::General, |k| (k == *host_var).then(|| "127.0.0.1".to_string())));
        assert!(inherited_env_is_dangerous(RubySettingsMode::General, |k| (k == *host_var).then(|| "prod.internal".to_string())));
        assert!(setting_is_safe(host_var, "localhost", RubySettingsMode::General));
        assert!(setting_is_safe(host_var, "127.0.0.1", RubySettingsMode::General));
        assert!(setting_is_safe(host_var, "::1", RubySettingsMode::General));
        assert!(!setting_is_safe(host_var, "prod.internal", RubySettingsMode::General));
        assert!(!setting_is_safe(host_var, "localhost,prod.internal", RubySettingsMode::General));
    }
    for var in DB_CLIENT_OVERRIDE_VARS {
        assert!(inherited_env_is_dangerous(RubySettingsMode::General, |k| (k == *var).then(|| "prod".to_string())));
        assert!(!setting_is_safe(var, "prod", RubySettingsMode::General));
        assert!(!setting_is_safe(var, "5432", RubySettingsMode::TestOrTestDb));
    }
}
