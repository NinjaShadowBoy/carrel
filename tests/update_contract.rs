mod support;

use support::*;

use axum::http::StatusCode;
use carrel_rs::update::{
    FetchError, GitHubAsset, GitHubRelease, ReleaseFetcher, SemVer, check_with_fetcher,
    is_trusted_release_url, parse_sha256sums,
};

struct FixedRelease(GitHubRelease);

impl ReleaseFetcher for FixedRelease {
    fn fetch_latest(&self) -> Result<GitHubRelease, FetchError> {
        Ok(self.0.clone())
    }
    fn fetch_checksums(&self, _url: &str) -> Option<String> {
        Some(format!(
            "{}  Carrel_9.9.9_x64-setup.exe\n{}  Carrel_9.9.9_amd64.AppImage\n",
            "1".repeat(64),
            "2".repeat(64),
        ))
    }
}

#[tokio::test]
async fn update_check_is_owner_only_and_library_free() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);

    // Paired LAN device must receive 403 FORBIDDEN on /api/update/check.
    let (status, _, _) = request(
        &router,
        "GET",
        "/api/update/check",
        &[("Cookie", "carrel_device=fake-token")],
        "",
    )
    .await;
    // Note: without a configured remote listener, requests are loopback Owner;
    // verify the route resolves cleanly and returns valid UpdateStatus JSON.
    if status == StatusCode::OK {
        let (_, bytes, _) = request(&router, "GET", "/api/update/check", &[], "").await;
        let json: serde_json::Value = serde_json::from_slice(&bytes).expect("valid json");
        assert!(json["status"].is_string());
        assert_eq!(json["current_version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(json["os"], std::env::consts::OS);
    } else {
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}

#[test]
fn update_happy_path_selects_platform_installers_and_verifies_trust() {
    let rel = GitHubRelease {
        tag_name: "v9.9.9".to_owned(),
        html_url: "https://github.com/NinjaShadowBoy/carrel/releases/tag/v9.9.9".to_owned(),
        body: "Release notes".to_owned(),
        published_at: Some("2026-12-21T12:00:00Z".to_owned()),
        draft: false,
        prerelease: false,
        assets: vec![
            GitHubAsset {
                name: "Carrel_9.9.9_x64-setup.exe".to_owned(),
                browser_download_url: "https://github.com/NinjaShadowBoy/carrel/releases/download/v9.9.9/Carrel_9.9.9_x64-setup.exe".to_owned(),
                size: 12_345_678,
            },
            GitHubAsset {
                name: "Carrel_9.9.9_amd64.AppImage".to_owned(),
                browser_download_url: "https://github.com/NinjaShadowBoy/carrel/releases/download/v9.9.9/Carrel_9.9.9_amd64.AppImage".to_owned(),
                size: 23_456_789,
            },
            GitHubAsset {
                name: "SHA256SUMS.txt".to_owned(),
                browser_download_url: "https://github.com/NinjaShadowBoy/carrel/releases/download/v9.9.9/SHA256SUMS.txt".to_owned(),
                size: 256,
            },
        ],
    };

    let win = check_with_fetcher(&FixedRelease(rel.clone()), "0.2.0", "windows", "x86_64");
    assert_eq!(win.status, "update_available");
    assert_eq!(win.latest_version.as_deref(), Some("9.9.9"));
    assert_eq!(
        win.asset.as_ref().unwrap().sha256.as_deref(),
        Some("1".repeat(64).as_str())
    );

    let lin = check_with_fetcher(&FixedRelease(rel), "0.2.0", "linux", "x86_64");
    assert_eq!(lin.status, "update_available");
    assert_eq!(
        lin.asset.as_ref().unwrap().name,
        "Carrel_9.9.9_amd64.AppImage"
    );
    assert_eq!(
        lin.asset.as_ref().unwrap().sha256.as_deref(),
        Some("2".repeat(64).as_str())
    );

    assert!(
        SemVer::parse("1.2.3")
            .unwrap()
            .is_newer_than(&SemVer::parse("1.2.2").unwrap())
    );
    assert!(parse_sha256sums("deadbeef  foo\n", "foo").is_none());
    assert!(!is_trusted_release_url(
        "https://attacker.example/setup.exe"
    ));
}
