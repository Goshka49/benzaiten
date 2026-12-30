//! Folder of the command in the `PATH` of the user, on Windows. The installer calls it:
//! its own language cuts long texts, and would lose the end of a long `PATH`.

/// Argument that adds the folder of the command.
pub const ADD: &str = "--add-to-path";
/// Argument that takes it out.
pub const REMOVE: &str = "--remove-from-path";

/// The `PATH` with this folder at its end. `None` when it already has it.
pub fn with_folder(path: &str, folder: &str) -> Option<String> {
    if entries(path).any(|entry| is_folder(entry, folder)) {
        return None;
    }
    let separator = if path.is_empty() || path.ends_with(';') {
        ""
    } else {
        ";"
    };
    let quote = if folder.contains(';') { "\"" } else { "" };
    Some(format!("{path}{separator}{quote}{folder}{quote}"))
}

/// The `PATH` without this folder. `None` when it does not have it.
pub fn without_folder(path: &str, folder: &str) -> Option<String> {
    let kept: Vec<&str> = entries(path)
        .filter(|entry| !is_folder(entry, folder))
        .collect();
    let changed = kept.len() < entries(path).count();
    changed.then(|| kept.join(";"))
}

/// Parts of a `PATH`, as they are written. A semicolon between quotes is in a name.
fn entries(path: &str) -> impl Iterator<Item = &str> {
    // With a quote that is not closed, all the semicolons count.
    let quotes = path.matches('"').count().is_multiple_of(2);
    let mut quoted = false;
    path.split(move |c| {
        quoted ^= c == '"' && quotes;
        c == ';' && !quoted
    })
}

fn is_folder(entry: &str, folder: &str) -> bool {
    let name = |text: &str| {
        let text = text.replace('"', "").to_lowercase();
        text.trim().trim_end_matches('\\').to_string()
    };
    name(entry) == name(folder)
}

/// Adds the command of the application to the `PATH` of the user.
#[cfg(windows)]
pub fn install() -> anyhow::Result<()> {
    registry::change(with_folder)
}

/// Takes the command of the application out of the `PATH` of the user.
#[cfg(windows)]
pub fn uninstall() -> anyhow::Result<()> {
    registry::change(without_folder)
}

#[cfg(windows)]
mod registry {
    use std::io::ErrorKind;

    use anyhow::{bail, Context, Result};
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_SZ};
    use winreg::{RegKey, RegValue};

    /// A value that cannot be read whole is left as it is.
    pub fn change(edit: impl Fn(&str, &str) -> Option<String>) -> Result<()> {
        let program = std::env::current_exe()?;
        let folder = program.with_file_name("bin");
        let folder = folder
            .to_str()
            .context("the folder of the command is not valid Unicode")?;
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)
            .context("cannot open the environment of the user")?;
        let (path, kind) = match key.get_raw_value("Path") {
            Ok(value) => {
                if !matches!(value.vtype, REG_SZ | REG_EXPAND_SZ) {
                    bail!("the PATH of the user is not a text");
                }
                let path = super::decode(&value.bytes)
                    .context("the PATH of the user is not a valid text")?;
                (path, value.vtype)
            }
            Err(err) if err.kind() == ErrorKind::NotFound => (String::new(), REG_EXPAND_SZ),
            Err(err) => return Err(err).context("cannot read the PATH of the user"),
        };
        if let Some(path) = edit(&path, folder) {
            let value = RegValue {
                bytes: super::encode(&path).into(),
                vtype: kind,
            };
            key.set_raw_value("Path", &value)
                .context("cannot write the PATH of the user")?;
        }
        Ok(())
    }
}

/// Text of the registry. `None` when a part of it would be lost.
#[cfg(any(windows, test))]
fn decode(bytes: &[u8]) -> Option<String> {
    let (units, rest) = bytes.as_chunks::<2>();
    let text = String::from_utf16(
        &units
            .iter()
            .map(|u| u16::from_le_bytes(*u))
            .collect::<Vec<_>>(),
    );
    let text = text.ok()?;
    let text = text.trim_end_matches('\0');
    (rest.is_empty() && !text.contains('\0')).then(|| text.to_string())
}

#[cfg(any(windows, test))]
fn encode(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().chain([0]);
    units.flat_map(u16::to_le_bytes).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIN: &str = r"C:\Users\Zoé\AppData\Local\Benzaiten\bin";

    #[test]
    fn a_folder_goes_at_the_end() {
        let with = |path| with_folder(path, BIN);
        assert_eq!(with(""), Some(BIN.to_string()));
        assert_eq!(with(r"C:\a"), Some(format!(r"C:\a;{BIN}")));
        assert_eq!(with(r"C:\a;"), Some(format!(r"C:\a;{BIN}")));
        assert_eq!(
            with(r"%USERPROFILE%\x;;C:\B\"),
            Some(format!(r"%USERPROFILE%\x;;C:\B\;{BIN}"))
        );
    }

    #[test]
    fn a_folder_is_added_once() {
        let upper = BIN.to_uppercase();
        for same in [BIN, &upper, &format!(r"{BIN}\"), &format!("\"{BIN}\"")] {
            assert_eq!(with_folder(&format!(r"C:\a;{same};C:\b"), BIN), None);
        }
        // A longer path is another folder.
        assert!(with_folder(&format!(r"{BIN}\more"), BIN).is_some());
    }

    #[test]
    fn a_folder_with_a_semicolon_is_quoted() {
        let path = with_folder(r"C:\a", r"C:\x;y\bin").unwrap();
        assert_eq!(path, r#"C:\a;"C:\x;y\bin""#);
        assert_eq!(with_folder(&path, r"C:\x;y\bin"), None);
        let without = without_folder(&path, r"C:\x;y\bin");
        assert_eq!(without.as_deref(), Some(r"C:\a"));
    }

    #[test]
    fn only_this_folder_is_taken_out() {
        let without = |path: String| without_folder(&path, BIN);
        assert_eq!(without(BIN.to_string()).as_deref(), Some(""));
        assert_eq!(without(format!("{BIN};b")).as_deref(), Some("b"));
        assert_eq!(
            without(format!(r"%A%\x;;{BIN}\;C:\B\;;")).as_deref(),
            Some(r"%A%\x;;C:\B\;;")
        );
        assert_eq!(
            without(format!("a;{BIN};b;\"{BIN}\"")).as_deref(),
            Some("a;b")
        );
        assert_eq!(without(r"C:\a;;".to_string()), None);
        assert_eq!(without(String::new()), None);
    }

    #[test]
    fn a_quote_that_is_not_closed_hides_nothing() {
        let path = format!("\"C:\\a;{BIN}");
        assert_eq!(with_folder(&path, BIN), None);
        assert_eq!(without_folder(&path, BIN).as_deref(), Some("\"C:\\a"));
    }

    #[test]
    fn a_text_of_the_registry_is_read_whole_or_not_at_all() {
        assert_eq!(decode(&encode("C:\\é;😀")).as_deref(), Some("C:\\é;😀"));
        // Some programs forget the zero at the end, others write two.
        assert_eq!(decode(b"a\0").as_deref(), Some("a"));
        assert_eq!(decode(b"a\0\0\0\0\0").as_deref(), Some("a"));
        assert_eq!(decode(b"").as_deref(), Some(""));
        assert_eq!(decode(b"a\0\0\0b\0"), None);
        assert_eq!(decode(b"a\0b"), None);
        assert_eq!(decode(&[0x00, 0xd8]), None);
    }
}
