//! Whether the system knows an app for a link's scheme (`claude-cli:`, `cursor:`…), so that GEDRoots
//! does not say it opened an agent that is not installed.

/// `Some(true)`: an app opens these links; `Some(false)`: none does; `None`: unknown.
pub fn can_open(url: &str) -> Option<bool> {
    let scheme = url.split_once(':')?.0;
    if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        return Some(false);
    }
    imp::has_handler(scheme)
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};

    pub fn has_handler(scheme: &str) -> Option<bool> {
        let url = NSURL::URLWithString(&NSString::from_str(&format!("{scheme}://")))?;
        Some(NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&url).is_some())
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use windows::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_COMMAND, AssocQueryStringW};
    use windows::core::{HSTRING, PCWSTR};

    pub fn has_handler(scheme: &str) -> Option<bool> {
        let mut len = 0u32;
        let scheme = HSTRING::from(scheme);
        // The size of the command that opens the scheme: an error when there is none.
        let res =
            unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_COMMAND, &scheme, PCWSTR::null(), None, &mut len) };
        Some(res.is_ok() && len > 0)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    /// The desktop's default app for `x-scheme-handler/<scheme>` (freedesktop).
    pub fn has_handler(scheme: &str) -> Option<bool> {
        let out = std::process::Command::new("xdg-mime")
            .args(["query", "default", &format!("x-scheme-handler/{scheme}")])
            .output()
            .ok()?;
        out.status.success().then(|| !String::from_utf8_lossy(&out.stdout).trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_what_is_not_a_scheme() {
        assert_eq!(super::can_open("no scheme here"), None);
        assert_eq!(super::can_open("bad scheme://x"), Some(false));
    }
}
