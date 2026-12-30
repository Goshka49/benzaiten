//! What the window and the engine say to each other, through the pipes of a
//! process, and what they tell to the interface.

use std::io::{self, ErrorKind, Read, Write};
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// A document and the choices of the user.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub path: PathBuf,
    pub template: Option<String>,
    pub lang: Option<String>,
    pub toc: Option<bool>,
    #[serde(default)]
    pub standards: Vec<String>,
    #[serde(default)]
    pub remote_images: bool,
    #[serde(default)]
    pub allow: Vec<PathBuf>,
}

/// What happens to a conversion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub id: u64,
    /// Changes each time the document is converted, and never comes back.
    pub version: u64,
    /// The pages of the versions before are gone, with the process that held
    /// them. If nothing is under way, no file is watched either.
    #[serde(default, skip_serializing_if = "is_false")]
    pub lost: bool,
    #[serde(flatten)]
    pub step: Step,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Step {
    Working,
    Ready {
        pages: Vec<Size>,
        messages: Vec<Message>,
    },
    Failed {
        messages: Vec<Message>,
    },
    /// The user stopped the conversion.
    Cancelled,
}

/// Size of a page, in points.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub level: Level,
    pub text: String,
    pub fix: Option<Fix>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warning,
    Note,
}

/// Change of the request that would solve the problem.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Fix {
    Allow { folder: String },
    RemoteImages,
}

fn is_false(value: &bool) -> bool {
    !value
}

/// From the window to the engine. An order with a `call` gets one answer.
#[derive(Debug, Serialize, Deserialize)]
pub enum Order {
    Preview {
        id: u64,
        /// Last version told to the interface: the next ones come after it.
        after: u64,
        request: Request,
    },
    Close,
    /// The answer holds the PDF, to be written at this path.
    Export {
        call: u64,
        path: PathBuf,
    },
    /// The answer holds a PNG image.
    Page {
        call: u64,
        version: u64,
        page: usize,
        width: u32,
    },
}

/// From the engine to the window.
#[derive(Debug, Serialize, Deserialize)]
pub enum Report {
    Step(Event),
    /// The data comes after it, unless there is an error.
    Answer {
        call: u64,
        error: Option<String>,
    },
}

/// Start of a frame. Some libraries of the engine print a warning, which can only
/// be between two frames: what is not a frame is skipped.
const MARK: &[u8; 11] = b"\0benzaiten\n";

/// Longest text of a frame.
const MAX_TEXT: u32 = 256 * 1024 * 1024;

/// Writes a message, then data that is not text. A frame is the mark, both lengths,
/// the message in JSON, and the data.
pub fn write(mut to: impl Write, message: &impl Serialize, data: &[u8]) -> io::Result<()> {
    let too_long = |_| io::Error::new(ErrorKind::InvalidData, "too long");
    let text = serde_json::to_vec(message)?;
    let mut start = MARK.to_vec();
    for part in [&text, data] {
        let length = u32::try_from(part.len()).map_err(too_long)?;
        start.extend(length.to_le_bytes());
    }
    to.write_all(&start)?;
    to.write_all(&text)?;
    to.write_all(data)?;
    to.flush()
}

/// Reads the next frame. Fails at the end of the stream.
pub fn read<T: DeserializeOwned>(mut from: impl Read) -> io::Result<(T, Vec<u8>)> {
    let mut found = 0;
    while found < MARK.len() {
        let mut byte = [0];
        from.read_exact(&mut byte)?;
        // The first byte of the mark is nowhere else in it.
        found = match byte[0] {
            byte if byte == MARK[found] => found + 1,
            byte => usize::from(byte == MARK[0]),
        };
    }
    let mut lengths = [[0; 4]; 2];
    for length in &mut lengths {
        from.read_exact(length)?;
    }
    let [text, data] = lengths.map(u32::from_le_bytes);
    if text > MAX_TEXT {
        return Err(io::Error::new(ErrorKind::InvalidData, "too long"));
    }
    let text = read_part(&mut from, text)?;
    let data = read_part(&mut from, data)?;
    Ok((serde_json::from_slice(&text)?, data))
}

/// The memory grows with what arrives, not with the length that is announced.
fn read_part(from: impl Read, length: u32) -> io::Result<Vec<u8>> {
    let mut part = Vec::new();
    from.take(length.into()).read_to_end(&mut part)?;
    if part.len() < length as usize {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    Ok(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_have_the_form_that_the_interface_reads() {
        let event = Event {
            id: 1,
            version: 2,
            lost: false,
            step: Step::Failed {
                messages: vec![Message {
                    level: Level::Error,
                    text: "no".to_string(),
                    fix: Some(Fix::Allow {
                        folder: "/a \"b\"".to_string(),
                    }),
                }],
            },
        };
        let request = r#"{"path":"a","template":null,"lang":null,"toc":true,
            "standards":[],"remoteImages":true,"allow":["b"]}"#;
        let request: Request = serde_json::from_str(request).unwrap();
        assert!(request.remote_images && request.toc == Some(true));
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({
                "id": 1, "version": 2, "state": "failed",
                "messages": [{"level": "error", "text": "no",
                    "fix": {"kind": "allow", "folder": "/a \"b\""}}],
            })
        );
        assert_eq!(
            serde_json::to_value(Fix::RemoteImages).unwrap(),
            serde_json::json!({"kind": "remote-images"})
        );
    }

    #[test]
    fn what_is_printed_between_two_frames_is_skipped() {
        let mut stream = b"Warning: one\n".to_vec();
        write(&mut stream, &1, b"data\n\0benzaiten\n").unwrap();
        stream.extend(b"two \0md\0");
        write(&mut stream, &2, b"").unwrap();
        let mut from = &stream[..];
        let (first, data) = read::<u64>(&mut from).unwrap();
        assert_eq!((first, &data[..]), (1, &b"data\n\0benzaiten\n"[..]));
        assert_eq!(read::<u64>(&mut from).unwrap(), (2, Vec::new()));
        assert!(read::<u64>(&mut from).is_err());
        // A frame that is cut.
        let mut cut = Vec::new();
        write(&mut cut, &3, b"data").unwrap();
        cut.pop();
        assert!(read::<u64>(&cut[..]).is_err());
    }
}
