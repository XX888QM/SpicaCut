use serde_json::{json, Value};
use std::process::Command;
use yunxin_mcp::{clients, Edition};

#[test]
fn generic_config_keeps_existing_identifiers() {
    for (customer, server, app_id) in [(false, "yunxin-jianji", "com.yunxinzc.jianji"), (true, "yunxin-jianji-pro", "com.yunxinzc.jianji.pro")] {
        let edition = Edition { customer };
        assert_eq!(edition.app_name(), "帧穗 SpicaCut");
        assert_eq!(edition.server_name(), server);
        assert_eq!(edition.app_id(), app_id);
        let rows = clients::list(server, "/bin/yunxin-mcp");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "stdio");
        assert_eq!(rows[0].connected, None);
        let config: Value = serde_json::from_str(&rows[0].config).unwrap();
        assert_eq!(config["mcpServers"][server], json!({ "command": "/bin/yunxin-mcp", "args": [] }));
    }
}

#[test]
fn copied_json_round_trips_server_names_and_launcher_paths() {
    for server in ["yunxin-jianji-rs", "yunxin-jianji-rs-pro", "自定义\"服务\\名称"] {
        for command in [
            "/Applications/帧穗 SpicaCut.app/Contents/MacOS/yunxin-mcp",
            "/Users/o'brien/bin/yunxin mcp",
            "C:\\Program Files\\帧穗\\yunxin-mcp.exe",
            "/tmp/a\"b/yunxin-mcp",
            "/x/+/=?&%/yunxin-mcp",
            "/a''b/\\'c",
            "/tmp/换\n行\t🎬/yunxin-mcp",
        ] {
            let rows = clients::list(server, command);
            let parsed: Value = serde_json::from_str(&rows[0].config).unwrap();
            assert_eq!(parsed, json!({ "mcpServers": { (server): { "command": command, "args": [] } } }));
        }
    }
}

#[test]
fn cli_does_not_offer_a_bare_command_or_guess_the_bridge() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mcp.json");
    let before = r#"{"mcpServers":{"other":{"command":"keep"}}}"#;
    std::fs::write(&file, before).unwrap();
    let exe = env!("CARGO_BIN_EXE_yunxin-mcp");
    let run = |args: &[&str], data: Option<&std::path::Path>| {
        let mut command = Command::new(exe);
        command
            .current_dir(dir.path())
            .env("HOME", dir.path())
            .env("USERPROFILE", dir.path())
            .env("APPDATA", dir.path())
            .env_remove("YUNXIN_EDITION")
            .env_remove("YUNXIN_APP")
            .env_remove("YUNXIN_DATA_DIR");
        if let Some(data) = data {
            command.env("YUNXIN_DATA_DIR", data);
        }
        command.args(args).output().unwrap()
    };
    for (args, data) in [
        (&["clients"][..], None),
        (&["clients"], Some(dir.path())),
        (&[], None),
        (&[], Some(std::path::Path::new(""))),
        (&[], Some(std::path::Path::new("relative"))),
    ] {
        let output = run(args, data);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("设置 → 连接 AI"));
    }
    for args in [&["connect", "stdio"][..], &["connect", "stdio", "--off"], &["connect", "mcp.json"]] {
        let output = run(args, Some(dir.path()));
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("手动管理"));
    }
    assert_eq!(std::fs::read_to_string(file).unwrap(), before);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
