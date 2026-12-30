//! Link to the command, on macOS: `/usr/local/bin` is in the `PATH` of every terminal
//! there. The link leads into the application, so the command follows its updates.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Serialize;

pub const LINK: &str = "/usr/local/bin/benzaiten";

/// Place of the command in an application.
const IN_BUNDLE: &str = "Contents/MacOS/benzaiten";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// The link leads to the command of this application.
    Installed,
    /// Nothing, or the link of an application that was moved or replaced.
    Missing,
    /// A command that was installed in another way.
    Other,
}

/// Command that comes with this program, in the same application.
pub fn bundled(program: &Path) -> Option<PathBuf> {
    let command = program.with_file_name("benzaiten");
    (in_bundle(&command) && command.is_file()).then_some(command)
}

fn in_bundle(command: &Path) -> bool {
    command.ends_with(IN_BUNDLE)
        && command
            .ancestors()
            .nth(3)
            .and_then(Path::extension)
            .is_some_and(|extension| extension == "app")
}

/// What is at the place of the link.
pub fn state(link: &Path, command: &Path) -> Result<State> {
    let found = match fs::symlink_metadata(link) {
        Ok(found) => found,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(State::Missing),
        Err(err) => return Err(err).with_context(|| format!("cannot read {}", link.display())),
    };
    if found.is_dir() {
        bail!("{} is a folder: remove it first", link.display());
    }
    if !found.is_symlink() {
        return Ok(State::Other);
    }
    let target = fs::read_link(link).with_context(|| format!("cannot read {}", link.display()))?;
    Ok(if target == command && command.is_file() {
        State::Installed
    } else if in_bundle(&target) {
        State::Missing
    } else {
        State::Other
    })
}

/// Makes the link. `with_password(command, link)` does it with the rights of an
/// administrator, when the folder needs them. `false`: the user gave up.
pub fn install(
    link: &Path,
    command: &Path,
    replace: bool,
    with_password: impl FnOnce(&Path, &Path) -> Result<bool>,
) -> Result<bool> {
    // A disk image goes away, and macOS runs a downloaded application from a copy
    // until it is moved.
    let passing =
        command.starts_with("/Volumes") || command.iter().any(|part| part == "AppTranslocation");
    if passing || !command.is_file() {
        bail!("move Benzaiten to the Applications folder first, then open it from there");
    }
    match state(link, command)? {
        State::Installed => return Ok(true),
        State::Other if !replace => bail!("{} already exists", link.display()),
        State::Other | State::Missing => {}
    }
    match put(link, command) {
        Ok(()) => return Ok(true),
        Err(err)
            if matches!(
                err.kind(),
                ErrorKind::PermissionDenied | ErrorKind::NotFound
            ) => {}
        Err(err) => return Err(err).with_context(|| format!("cannot write {}", link.display())),
    }
    if !with_password(command, link)? {
        return Ok(false);
    }
    if state(link, command)? != State::Installed {
        bail!("{} was not created", link.display());
    }
    Ok(true)
}

/// In one step: a command that is there stays until the link is ready.
fn put(link: &Path, command: &Path) -> std::io::Result<()> {
    let new = link.with_file_name(format!(".benzaiten-{}", std::process::id()));
    symlink(command, &new)?;
    fs::rename(&new, link).inspect_err(|_| {
        let _ = fs::remove_file(&new);
    })
}

/// Makes the link after the password dialog of macOS, which shows `prompt`.
#[cfg(target_os = "macos")]
pub fn with_password(prompt: &str, command: &Path, link: &Path) -> Result<bool> {
    // The paths are arguments: they are never read as code.
    const SCRIPT: &str = r#"on run argv
    set theTarget to quoted form of (item 1 of argv)
    set theLink to quoted form of (item 2 of argv)
    set theFolder to quoted form of (item 3 of argv)
    do shell script "/bin/mkdir -p " & theFolder & " && /bin/ln -sfn " & theTarget & " " & theLink with prompt (item 4 of argv) with administrator privileges
end run"#;
    let folder = link.parent().context("the link has no folder")?;
    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", SCRIPT])
        .args([command, link, folder])
        .arg(prompt)
        .output()
        .context("cannot ask for the password")?;
    outcome(
        output.status.success(),
        &String::from_utf8_lossy(&output.stderr),
    )
}

/// Answer of the password dialog. Its text is translated, not its number.
pub fn outcome(success: bool, stderr: &str) -> Result<bool> {
    if success {
        return Ok(true);
    }
    if stderr.contains("(-128)") {
        return Ok(false);
    }
    bail!("cannot install the command: {}", stderr.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder for the link, and a bundle that holds the command.
    fn place() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let command = bundle(dir.path(), "Benzaiten.app");
        fs::create_dir(dir.path().join("bin")).unwrap();
        let link = dir.path().join("bin/benzaiten");
        (dir, link, command)
    }

    fn bundle(folder: &Path, name: &str) -> PathBuf {
        let programs = folder.join(name).join("Contents/MacOS");
        fs::create_dir_all(&programs).unwrap();
        fs::write(programs.join("benzaiten"), "").unwrap();
        programs.join("benzaiten")
    }

    fn no_password(_: &Path, _: &Path) -> Result<bool> {
        panic!("the password is not needed")
    }

    #[test]
    fn the_command_is_the_one_of_the_bundle() {
        let (dir, _, command) = place();
        assert_eq!(
            bundled(&command.with_file_name("benzaiten-app")),
            Some(command)
        );
        // Not in a bundle, as with `cargo run`.
        fs::write(dir.path().join("benzaiten"), "").unwrap();
        assert_eq!(bundled(&dir.path().join("benzaiten-app")), None);
        // A bundle without the command.
        let empty = dir.path().join("b.app/Contents/MacOS");
        fs::create_dir_all(&empty).unwrap();
        assert_eq!(bundled(&empty.join("benzaiten-app")), None);
    }

    #[test]
    fn a_new_link_starts_the_command() {
        let (_dir, link, command) = place();
        assert_eq!(state(&link, &command).unwrap(), State::Missing);
        assert!(install(&link, &command, false, no_password).unwrap());
        assert_eq!(fs::read_link(&link).unwrap(), command);
        assert_eq!(state(&link, &command).unwrap(), State::Installed);
        // Nothing else stays in the folder.
        assert_eq!(fs::read_dir(link.parent().unwrap()).unwrap().count(), 1);
        assert!(install(&link, &command, false, no_password).unwrap());
    }

    #[test]
    fn the_link_of_a_moved_application_is_moved() {
        let (dir, link, command) = place();
        let gone = dir.path().join("Old.app/Contents/MacOS/benzaiten");
        for old in [gone, bundle(dir.path(), "Copy.app")] {
            let _ = fs::remove_file(&link);
            symlink(old, &link).unwrap();
            assert_eq!(state(&link, &command).unwrap(), State::Missing);
            assert!(install(&link, &command, false, no_password).unwrap());
            assert_eq!(state(&link, &command).unwrap(), State::Installed);
        }
    }

    #[test]
    fn another_command_is_only_replaced_on_request() {
        let (dir, link, command) = place();
        fs::write(&link, "from the archive").unwrap();
        assert_eq!(state(&link, &command).unwrap(), State::Other);
        assert!(install(&link, &command, false, no_password).is_err());
        assert_eq!(fs::read(&link).unwrap(), b"from the archive");
        assert!(install(&link, &command, true, no_password).unwrap());
        assert_eq!(state(&link, &command).unwrap(), State::Installed);

        fs::remove_file(&link).unwrap();
        symlink(dir.path().join("store/benzaiten"), &link).unwrap();
        assert_eq!(state(&link, &command).unwrap(), State::Other);
    }

    #[test]
    fn a_folder_is_never_replaced() {
        let (_dir, link, command) = place();
        fs::create_dir(&link).unwrap();
        assert!(state(&link, &command).is_err());
        assert!(install(&link, &command, true, no_password).is_err());
        assert_eq!(fs::read_dir(&link).unwrap().count(), 0);
    }

    #[test]
    fn a_place_that_does_not_last_is_refused() {
        let (_dir, link, _) = place();
        for folder in [
            "/Volumes/Benzaiten",
            "/private/var/folders/x/T/AppTranslocation/1A/d",
        ] {
            let command = Path::new(folder).join("Benzaiten.app/Contents/MacOS/benzaiten");
            let error = install(&link, &command, false, no_password).unwrap_err();
            assert!(error.to_string().contains("Applications"), "{error}");
        }
    }

    #[test]
    fn the_password_is_asked_when_the_folder_needs_it() {
        let (dir, _, command) = place();
        let link = dir.path().join("missing/benzaiten");
        // The user gives up.
        assert!(!install(&link, &command, false, |_, _| Ok(false)).unwrap());
        let with_rights = |target: &Path, link: &Path| {
            fs::create_dir(link.parent().unwrap())?;
            symlink(target, link)?;
            Ok(true)
        };
        assert!(install(&link, &command, false, with_rights).unwrap());
        assert_eq!(state(&link, &command).unwrap(), State::Installed);
        // A success that did nothing is told.
        fs::remove_dir_all(link.parent().unwrap()).unwrap();
        assert!(install(&link, &command, false, |_, _| Ok(true)).is_err());
    }

    #[test]
    fn a_closed_password_dialog_is_not_a_failure() {
        assert!(outcome(true, "").unwrap());
        assert!(!outcome(false, "0:9: execution error: Annulé. (-128)\n").unwrap());
        let error = outcome(false, "ln: no\n").unwrap_err();
        assert!(error.to_string().contains("ln: no"));
    }
}
