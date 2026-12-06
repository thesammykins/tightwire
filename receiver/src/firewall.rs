//! The firewall rule for a chosen network adapter (SPEC §10).
//!
//! The installer's rule "Tightwire (UDP)" covers Private and Domain networks.
//! A direct cable between the Mac and the PC has no gateway, so Windows calls
//! it an "Unidentified network" and makes it Public again on every reconnect,
//! and that rule stops matching. When the user picks an adapter the tray adds
//! a second rule tied to that adapter for every network category, still
//! limited to Tightwire's ports, `tightwire.exe` and the local subnet. Picking
//! "All adapters" removes it. Changing a firewall rule needs administrator
//! rights, so the tray runs the script through one UAC prompt.

use std::path::Path;

use crate::protocol;

pub const ADAPTER_RULE: &str = "Tightwire (UDP, chosen adapter)";

/// PowerShell that replaces the adapter rule with one for `alias`, or only
/// removes it when `alias` is None.
pub fn adapter_rule_script(exe: &Path, alias: Option<&str>) -> String {
    let q = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let mut s = format!(
        "$ErrorActionPreference = 'Stop'\n\
         Get-NetFirewallRule -DisplayName {rule} -ErrorAction SilentlyContinue | Remove-NetFirewallRule\n",
        rule = q(ADAPTER_RULE)
    );
    if let Some(alias) = alias {
        s += &format!(
            "New-NetFirewallRule -DisplayName {rule} -Direction Inbound -Action Allow -Protocol UDP \
             -LocalPort {},{} -Program {exe} -Profile Any -InterfaceAlias {alias} \
             -RemoteAddress LocalSubnet | Out-Null\n",
            protocol::DEFAULT_PORT,
            protocol::PAIR_PORT,
            rule = q(ADAPTER_RULE),
            exe = q(&exe.display().to_string()),
            alias = q(alias),
        );
    }
    s + "exit 0\n"
}

/// Runs `script` in an elevated, hidden PowerShell and waits for it. Blocks
/// until the user answers the UAC prompt: call it off the UI thread.
#[cfg(windows)]
pub fn run_elevated(script: &str) -> Result<(), String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows::Win32::UI::Shell::{
        SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::{HSTRING, w};

    const ERROR_CANCELLED: i32 = 1223;
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let params = HSTRING::from(format!(
        "-NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand {}",
        base64(&utf16)
    ));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: w!("powershell.exe"),
        lpParameters: windows::core::PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` and the strings it points to live until the call returns;
    // the process handle is closed below.
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return Err(if e.code().0 & 0xFFFF == ERROR_CANCELLED {
                "the administrator prompt was declined".into()
            } else {
                format!("could not start PowerShell as administrator: {e}")
            });
        }
        if info.hProcess.is_invalid() {
            return Err("PowerShell started without a process handle".into());
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        let got = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        got.map_err(|e| format!("could not read PowerShell's exit code: {e}"))?;
        if code != 0 {
            return Err(format!("PowerShell exited with code {code}"));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= c.len() {
                T[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}
