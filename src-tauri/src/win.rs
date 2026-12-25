//! PowerShell / Windows コマンド呼び出し（コンソール窓を出さない）
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn cmd(exe: &str) -> Command {
    let mut c = Command::new(exe);
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

/// PowerShell を実行して標準出力（UTF-8）を返す
pub fn powershell(script: &str) -> Result<String, String> {
    let full = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8;$ErrorActionPreference='Stop';{script}"
    );
    let out = cmd("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &full,
        ])
        .output()
        .map_err(|e| format!("PowerShell を起動できません: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// PowerShell の単一引用符文字列にする（' を '' に）
pub fn ps_quote(s: &str) -> String {
    format!(
        "'{}'",
        s.replace('\'', "''")
            .replace(['\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'], "''")
    )
}

/// ConvertTo-Json は要素1件だとオブジェクト単体になるので配列に揃える
pub fn json_array(s: &str) -> Vec<serde_json::Value> {
    match serde_json::from_str::<serde_json::Value>(s.trim()) {
        Ok(serde_json::Value::Array(a)) => a,
        Ok(v @ serde_json::Value::Object(_)) => vec![v],
        _ => vec![],
    }
}

pub fn is_admin() -> bool {
    powershell("([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)")
        .map(|s| s.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}
