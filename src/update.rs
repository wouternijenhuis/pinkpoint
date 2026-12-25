//! Finds a newer version in GitHub's list of releases.

use serde_json::Value;

/// The file that a release must have.
pub const FILE: &str = "Pinkpoint.exe";
/// Far above the real size. Anything larger is not Pinkpoint.
pub const LARGEST: u64 = 32 * 1024 * 1024;
const LONGEST_NOTES: usize = 6000;

pub const HOUR: u64 = 60 * 60 * 1000;
pub const DAY: u64 = 24 * HOUR;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    /// Reads `0.3.0` or `v0.3.0`, and nothing else.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut next = || {
            let part = parts.next()?;
            let plain = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
            plain.then(|| part.parse().ok()).flatten()
        };
        let version = Self([next()?, next()?, next()?]);
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub size: u64,
    pub sha256: [u8; 32],
    pub notes: String,
}

impl Release {
    /// Where the file is on github.com. Built here, so an answer can never point elsewhere.
    pub fn path(&self, repository: &str) -> String {
        format!("/{repository}/releases/download/v{}/{FILE}", self.version)
    }
}

/// The newest release above `current` that has a usable file. Pre-releases count too.
pub fn newest(releases: &Value, current: Version) -> Option<Release> {
    releases
        .as_array()?
        .iter()
        .filter(|release| release["draft"] == false)
        .filter_map(read)
        .filter(|release| release.version > current)
        .max_by_key(|release| release.version)
}

fn read(release: &Value) -> Option<Release> {
    let tag = release["tag_name"].as_str()?;
    let version = Version::parse(tag)?;
    // The address of the file is made from the version, so the tag must be exactly that.
    if tag != format!("v{version}") {
        return None;
    }
    let file = release["assets"]
        .as_array()?
        .iter()
        .find(|asset| asset["name"] == FILE && asset["state"] == "uploaded")?;
    let size = file["size"].as_u64()?;
    let sha256 = checksum(file["digest"].as_str()?.strip_prefix("sha256:")?)?;
    let notes = release["body"].as_str().unwrap_or("").trim();
    (size > 0 && size <= LARGEST).then(|| Release {
        version,
        size,
        sha256,
        notes: notes.chars().take(LONGEST_NOTES).collect(),
    })
}

fn checksum(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

/// Milliseconds until the next look. `checked` is when GitHub last answered. A clock that was
/// set back does not stop the looking.
pub fn wait(now: u64, checked: u64) -> u64 {
    if checked > now {
        return 0;
    }
    (checked + DAY).saturating_sub(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn release(tag: &str) -> Value {
        json!({
            "tag_name": tag, "draft": false, "prerelease": true, "body": "\n- New\n",
            "assets": [
                {"name": "Pinkpoint.exe.sha256", "state": "uploaded", "size": 80, "digest": format!("sha256:{}", "00".repeat(32))},
                {"name": "Pinkpoint.exe", "state": "uploaded", "size": 900_000, "digest": format!("sha256:{}", "aB".repeat(32)),
                 "browser_download_url": "https://elsewhere.example/x.exe"},
            ],
        })
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(version("v0.10.0") > version("0.9.9"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert_eq!(version("v0.3.0").to_string(), "0.3.0");
        for wrong in [
            "",
            "v",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.+3",
            "1.2.3-beta",
            "1..3",
            " 1.2.3",
            "1.2.99999999999",
        ] {
            assert_eq!(Version::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn finds_the_newest_release() {
        let list = json!([
            release("v0.3.1"),
            release("v0.10.0"),
            release("v0.4.0"),
            release("nightly")
        ]);
        let found = newest(&list, version("0.3.0")).unwrap();
        assert_eq!(found.version, version("0.10.0"));
        assert_eq!((found.size, found.sha256), (900_000, [0xab; 32]));
        assert_eq!(found.notes, "- New");
        assert_eq!(
            found.path("someone/pinkpoint"),
            "/someone/pinkpoint/releases/download/v0.10.0/Pinkpoint.exe"
        );
        assert_eq!(newest(&list, version("0.10.0")), None);
        assert_eq!(newest(&list, version("0.11.0")), None);
    }

    #[test]
    fn skips_releases_that_cannot_be_trusted() {
        let current = version("0.3.0");
        let change = |change: &dyn Fn(&mut Value)| {
            let mut one = release("v0.4.0");
            change(&mut one);
            newest(&json!([one]), current)
        };
        assert!(change(&|_| {}).is_some());
        assert_eq!(change(&|one| one["draft"] = json!(true)), None);
        assert_eq!(change(&|one| one["tag_name"] = json!("0.4.0")), None);
        assert_eq!(change(&|one| one["tag_name"] = json!("v0.04.0")), None);
        assert_eq!(change(&|one| one["assets"] = json!([])), None);
        assert_eq!(
            change(&|one| one["assets"][1]["state"] = json!("starter")),
            None
        );
        assert_eq!(
            change(&|one| one["assets"][1]["digest"] = json!(null)),
            None
        );
        assert_eq!(
            change(&|one| one["assets"][1]["digest"] = json!("sha256:12")),
            None
        );
        assert_eq!(
            change(&|one| one["assets"][1]["digest"] = json!(format!("sha512:{}", "ab".repeat(32)))),
            None
        );
        assert_eq!(change(&|one| one["assets"][1]["size"] = json!(0)), None);
        assert_eq!(
            change(&|one| one["assets"][1]["size"] = json!(LARGEST + 1)),
            None
        );
        assert_eq!(newest(&json!({"message": "rate limit"}), current), None);
    }

    #[test]
    fn looks_once_a_day() {
        assert_eq!(wait(DAY * 100, 0), 0);
        assert_eq!(wait(DAY * 100, DAY * 100), DAY);
        assert_eq!(wait(DAY * 100, DAY * 100 - HOUR), DAY - HOUR);
        assert_eq!(wait(DAY * 100, DAY * 200), 0);
    }
}
