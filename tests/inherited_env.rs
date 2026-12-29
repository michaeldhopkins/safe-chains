#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::path::Path;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_safe-chains")
}

fn run_cli(home: &Path, proj: &Path, envs: &[(&str, Option<&str>)], command: &str) -> i32 {
    let mut cmd = Command::new(bin());
    cmd.args(["--cwd", &proj.to_string_lossy(), "--root", &proj.to_string_lossy(), command])
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("PAGER")
        .env_remove("RAILS_ENV")
        .env_remove("RACK_ENV")
        .env_remove("DATABASE_URL")
        .env_remove("RAKEOPT");
    for (key, value) in envs {
        match value {
            Some(v) => {
                cmd.env(key, v);
            }
            None => {
                cmd.env_remove(key);
            }
        }
    }
    cmd.output().expect("run safe-chains").status.code().unwrap_or(-1)
}

#[test]
fn inherited_pager_refuses_other_pagers_and_allows_cat_and_less() {
    let home = tempfile::tempdir().expect("tempdir");
    let proj = home.path().join("projects/app");
    std::fs::create_dir_all(&proj).expect("mkdir proj");

    for dangerous in ["more", "/usr/bin/more", "more -s", "bat", "pax", "cat /etc/passwd"] {
        assert_eq!(
            run_cli(home.path(), &proj, &[("PAGER", Some(dangerous))], "zless -p foo a.gz"),
            1,
            "inherited PAGER={dangerous} must ask"
        );
    }
    for harmless in
        [None, Some(""), Some("less"), Some("/usr/bin/less"), Some("less -R"), Some("cat"), Some("/bin/cat"), Some("/usr/bin/cat")]
    {
        assert_eq!(run_cli(home.path(), &proj, &[("PAGER", harmless)], "zless -p foo a.gz"), 0, "inherited PAGER={harmless:?} must allow");
    }
}

#[test]
fn inherited_rails_and_rake_env_vars_refuse_dangerous_values() {
    let home = tempfile::tempdir().expect("tempdir");
    let proj = home.path().join("projects/app");
    std::fs::create_dir_all(&proj).expect("mkdir proj");

    let test_commands = [
        "rake test", "rake test:db", "rake db:test:prepare", "rails test", "rails db:test:prepare", "rspec", "parallel_rspec spec",
        "parallel_test test", "cucumber", "bundle exec rake test", "bundle exec rails test", "bundle exec rspec",
        "bundle exec parallel_rspec spec", "bundle exec cucumber",
    ];
    let general_commands = [
        "rake -T", "rake -P", "rake routes", "rails --version", "rails routes", "rails about", "rails generate model User",
        "bundle exec rake -T", "bundle exec rails routes",
    ];
    let test_only_envs: &[(&str, &str)] = &[("RAILS_ENV", "development"), ("RACK_ENV", "development")];
    let non_local_envs: &[(&str, &str)] =
        &[("RAILS_ENV", "production"), ("RACK_ENV", "production"), ("DATABASE_URL", "postgres://prod/app")];
    for &(key, val) in test_only_envs {
        for cmd in test_commands {
            assert_eq!(run_cli(home.path(), &proj, &[(key, Some(val))], cmd), 1, "inherited {key}={val} must ask on `{cmd}`");
        }
        for cmd in general_commands {
            assert_eq!(run_cli(home.path(), &proj, &[(key, Some(val))], cmd), 0, "inherited {key}={val} must allow `{cmd}`");
        }
    }
    for &(key, val) in non_local_envs {
        for cmd in test_commands.into_iter().chain(general_commands) {
            assert_eq!(run_cli(home.path(), &proj, &[(key, Some(val))], cmd), 1, "inherited {key}={val} must ask on `{cmd}`");
        }
    }
    for cmd in test_commands.into_iter().chain(general_commands) {
        assert_eq!(run_cli(home.path(), &proj, &[("RAKEOPT", Some("-f/tmp/Rakefile"))], cmd), 1, "inherited RAKEOPT must ask on `{cmd}`");
    }
    for envs in [vec![], vec![("RAILS_ENV", Some("test"))], vec![("RACK_ENV", Some("test"))]] {
        for cmd in test_commands.into_iter().chain(general_commands) {
            assert_eq!(run_cli(home.path(), &proj, &envs, cmd), 0, "inherited {envs:?} must allow `{cmd}`");
        }
    }
}
