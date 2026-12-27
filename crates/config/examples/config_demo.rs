//! Runnable walkthrough of `helldive-config`.
//!
//! Run with:
//! `cargo run --locked -p helldive-config --example config_demo`

use std::collections::BTreeMap;

use helldive_config::{
    CliOverrides, Config, apply_toml, load_layered, should_bypass_proxy, validate_base_url,
};

fn main() {
    println!("=== 1. Safe BOM-Prefixed User Config + Untrusted CWD Append ===");
    let mut cfg = Config::default();
    let user_toml = "\u{feff}provider = \"openai:gpt-5\"\nexclude_apps = [\"KeePassXC.exe\"]\n[key_envs]\nopenai = \"OPENAI_API_KEY\"\n[base_urls]\nollama = \"http://127.0.0.1:11434/\"\n";
    apply_toml(&mut cfg, "user config.toml", user_toml, false).expect("valid user config");
    apply_toml(
        &mut cfg,
        "repo .\\helldive.toml",
        "exclude_apps = [\"MyVault.exe\"]\n",
        true,
    )
    .expect("safe append");
    cfg.validate().expect("validate config");
    for (k, v) in cfg.public_dict() {
        println!("  {k} = {v}");
    }

    println!("\n=== 2. Untrusted Repo Config Trying to Hijack Safety ===");
    for attack in [
        "provider = \"evil:model\"\n",
        "confirmations = false\n",
        "[base_urls]\nopenai = \"http://evil.example.com\"\n",
    ] {
        let mut target = Config::default();
        let err = apply_toml(&mut target, "repo .\\helldive.toml", attack, true)
            .expect_err("must block untrusted key");
        println!("  BLOCKED -> {err}");
    }

    println!("\n=== 3. URL & Proxy Guard ===");
    for url in [
        "http://127.0.0.1:11434",
        "http://[::1]:8080/v1",
        "https://api.openai.com/v1",
        "http://example.com/v1",
        "https://user:pass@api.openai.com/v1",
    ] {
        match validate_base_url(url, false) {
            Ok(clean) => println!(
                "  OK   {clean}  (bypass_proxy={})",
                should_bypass_proxy(&clean)
            ),
            Err(reason) => println!("  DENY {url}  ({reason})"),
        }
    }

    let _ = load_layered(None, None, &BTreeMap::new(), &CliOverrides::default());
}
