//! Zenterm x `zenpi` `50.168` DeepSeek & GPT series verification tests (`MST-021`, `C-ZT-V183-SPEC`).
//!
//! 1. `zenpi_bridge_v2_env_redaction_and_response_wait`: unconditional deterministic test of
//!    `ZenpiBridge::spawn_local_with_env` + `send_prompt_and_wait` + secret redaction.
//! 2. `zenpi_bridge_loopback_deepseek_and_gpt_series`: exercises the REAL `zenpi` binary
//!    against the in-process `50.168`-faithful SSE loopback gateway across DeepSeek
//!    (`deepseek-flash`, `deepseek-v4-pro`, `chat_completions`) and GPT (`gpt-6.3-astra`,
//!    `gpt-6.2-sol`, `responses`), verifying `read_file` tool execution, multi-turn recall,
//!    and zero secret leakage.
//! 3. `live_50168_deepseek_and_gpt_series` (`#[ignore]`): live integration test against
//!    `http://192.168.50.168:18080` (`cargo test -p zenterm-desktop --test zenpi_50168_models -- --ignored --nocapture`).
#![forbid(unsafe_code)]

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;
use zenterm_desktop::probe::zenpi_models::{
    CANARY_TOKEN, LoopbackGateway, live_50168_targets, resolve_zenpi_bin, run_bridge_model_check,
};
use zenterm_desktop::zenpi_bridge::ZenpiBridge;
use zenterm_srv::SynergyRegistry;

#[cfg(unix)]
#[test]
fn zenpi_bridge_v2_env_redaction_and_response_wait() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("mock_zenpi_v2.sh");
    std::fs::write(
        &script,
        r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"id":"p1"'*)
      printf '{"schema_version":1,"type":"event","sequence":1,"request_id":"p1","event":{"type":"tool_started","tool":"read_file","note":"key=%s"}}\n' "$ZENPI_API_KEY"
      printf '{"schema_version":1,"type":"event","sequence":2,"request_id":"p1","event":{"type":"tool_finished","tool":"read_file","ok":true}}\n'
      printf '{"schema_version":1,"id":"p1","type":"response","command":"prompt","success":true,"data":{"assistant":{"role":"assistant","content":"ALPHA_42","metadata":{"model":"%s"}}}}\n' "$ZENPI_MODEL"
      ;;
    *'"type":"shutdown"'*)
      printf '{"schema_version":1,"id":"shut","type":"response","command":"shutdown","success":true}\n'
      exit 0
      ;;
  esac
done
"#,
    )
    .unwrap();
    let mut perms = std::fs::metadata(&script).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script, perms).unwrap();

    let reg = SynergyRegistry::new();
    let bridge = ZenpiBridge::new(reg, Some(script));
    let secret = "sk-test-secret-do-not-leak-987654";
    bridge
        .spawn_local_with_env(
            "ag-v2".into(),
            "DeepSeek V2 Mock".into(),
            dir.path().to_path_buf(),
            dir.path().join("sess.jsonl"),
            vec![("ZENPI_API_KEY".into(), secret.into()), ("ZENPI_MODEL".into(), "deepseek-flash".into())],
        )
        .expect("spawn");

    let out = bridge
        .send_prompt_and_wait("ag-v2", "p1", "read token.txt", Duration::from_secs(5))
        .expect("response p1");
    assert!(out.success);
    assert_eq!(out.content.as_deref(), Some(CANARY_TOKEN));
    assert_eq!(out.model.as_deref(), Some("deepseek-flash"));

    let snap = bridge.worker_snapshot("ag-v2").expect("snapshot");
    assert_eq!(snap.tool_calls_observed, 1);
    assert_eq!(snap.last_model.as_deref(), Some("deepseek-flash"));
    assert!(!snap.summary.contains(secret));
    for line in bridge.recent_events("ag-v2") {
        assert!(!line.contains(secret), "secret leaked into event ring: {line}");
    }
    bridge.shutdown_worker("ag-v2");
}

#[test]
fn zenpi_bridge_loopback_deepseek_and_gpt_series() {
    let Some(zenpi_bin) = resolve_zenpi_bin() else {
        eprintln!("skipping real zenpi loopback model check: zenpi binary not present on this host");
        return;
    };
    let gw = LoopbackGateway::start().expect("start loopback gateway");
    for target in gw.targets() {
        let rep = run_bridge_model_check(&zenpi_bin, &target, Duration::from_secs(25));
        assert!(
            rep.passed,
            "loopback check failed for {} ({}/{}): {}",
            rep.model, rep.series, rep.wire_api, rep.detail
        );
        assert!(rep.tool_calls >= 1, "expected tool_calls >= 1 for {}", rep.model);
        assert_eq!(rep.secret_leaks, 0, "secret leaked for {}", rep.model);
    }
}

#[test]
#[ignore = "requires live LAN access to 192.168.50.168:18080 and local DeepSeek/GPT API keys"]
fn live_50168_deepseek_and_gpt_series() {
    let zenpi_bin = resolve_zenpi_bin().expect("zenpi binary required for live 50.168 test");
    let targets = live_50168_targets().expect("load live 50.168 targets");
    assert!(targets.iter().any(|t| t.series == "deepseek"));
    assert!(targets.iter().any(|t| t.series == "gpt"));
    for target in &targets {
        let rep = run_bridge_model_check(&zenpi_bin, target, Duration::from_secs(90));
        eprintln!(
            "LIVE 50.168 {} ({}/{}): passed={} ms={:.0} tools={} reported={} detail={}",
            rep.model,
            rep.series,
            rep.wire_api,
            rep.passed,
            rep.elapsed_ms,
            rep.tool_calls,
            rep.reported_model,
            rep.detail
        );
        assert!(
            rep.passed,
            "live 50.168 check failed for {} ({}/{}): {}",
            rep.model, rep.series, rep.wire_api, rep.detail
        );
        assert_eq!(rep.secret_leaks, 0);
    }
}
