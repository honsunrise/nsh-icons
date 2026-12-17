//! NSH has no write acknowledgement. Read back only on platforms where doing
//! so cannot prompt; web/iOS report Requested and retain manual-copy fallback.

use nsh_core::platform::Os;
use nsh_core::prelude::*;

/// What a copy achieved, as far as the host can prove.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// A silent clipboard read returned the exact text after writing.
    Copied,
    /// Sent to the host; success or failure cannot be confirmed.
    Requested,
}

/// Sends the text and reports the strongest outcome the host can prove.
/// Any read-back task is cancelled when the caller's component unmounts.
pub fn copy(text: String, done: impl FnOnce(Outcome) + 'static) {
    // Do not prompt for clipboard-read permission merely to confirm a copy.
    if text.is_empty() || !read_is_silent() {
        spawn(async move {
            let _ = set_clipboard_text(text).await;
            done(Outcome::Requested);
        });
        return;
    }

    spawn(async move {
        let _ = set_clipboard_text(text.clone()).await;
        let read_back = clipboard_text().await;
        done(if holds(&read_back, &text) {
            Outcome::Copied
        } else {
            Outcome::Requested
        });
    });
}

/// Clipboard reads on Web/iOS have user-visible permission or privacy costs.
fn read_is_silent() -> bool {
    !matches!(os(), Os::Web | Os::Ios)
}

/// Windows may normalize LF into CRLF.
fn holds(read_back: &str, text: &str) -> bool {
    fn lines(s: &str) -> impl Iterator<Item = &str> + '_ {
        s.split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
    }
    !text.is_empty() && (read_back == text || lines(read_back).eq(lines(text)))
}
