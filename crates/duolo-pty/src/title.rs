//! What a program says through the terminal title (OSC 0 / OSC 2): many agents animate a spinner there while they
//! work (Claude Code's braille dots, later quarter circles) and drop it once they stop. A program sets its title
//! on purpose, so this outlasts screen words across upgrades; it is read only for a program that does not report
//! its status (OSC 7501), and only once it has shown a spinner, so a plain shell or an agent that never animates
//! its title keeps the older rule (how recently it wrote anything).

use std::time::{Duration, Instant};

/// A spinner frame that stopped changing this long ago no longer counts as work: the program may have exited
/// (leaving its last title behind) or hung.
const STALE_SPINNER: Duration = Duration::from_secs(3);

/// The terminal title as the program last set it, kept by the parser (see [`vt100::Callbacks`]).
#[derive(Debug, Default)]
pub(crate) struct Title {
    /// The title currently set.
    text: String,
    /// When the title last changed while showing a spinner.
    spun_at: Option<Instant>,
}

impl Title {
    /// Whether the title says the program works: `None` until it has shown a spinner at all.
    pub(crate) fn working(&self) -> Option<bool> {
        let spun = self.spun_at?;
        Some(has_spinner(&self.text) && spun.elapsed() < STALE_SPINNER)
    }

    fn set(&mut self, text: String) {
        if has_spinner(&text) {
            self.spun_at = Some(Instant::now());
        }
        self.text = text;
    }
}

impl vt100::Callbacks for Title {
    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        self.set(String::from_utf8_lossy(title).into_owned());
    }
}

/// Animated activity glyphs agents put in their titles: braille dots (U+2800–U+28FF) and quarter circles
/// (U+25D0–U+25D3). Agent-specific marks (Gemini CLI's ✦) are left to its plugin's screen words.
fn has_spinner(title: &str) -> bool {
    title.chars().any(|c| matches!(c, '\u{2800}'..='\u{28ff}' | '\u{25d0}'..='\u{25d3}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser() -> vt100::Parser<Title> {
        vt100::Parser::new_with_callbacks(
            std::num::NonZeroU16::new(5).unwrap(),
            std::num::NonZeroU16::new(40).unwrap(),
            0,
            Title::default(),
        )
    }

    #[test]
    fn spinner_in_the_title_means_work() {
        let mut parser = parser();
        assert_eq!(parser.callbacks().working(), None, "no title yet");
        parser.process("\x1b]0;~/shop\x07".as_bytes());
        assert_eq!(parser.callbacks().working(), None, "a shell's title says nothing");
        parser.process("\x1b]0;\u{2810} Export orders\x07".as_bytes());
        assert_eq!(parser.callbacks().working(), Some(true));
        parser.process("\x1b]2;\u{25d1} Export orders\x1b\\".as_bytes());
        assert_eq!(parser.callbacks().working(), Some(true));
        parser.process("\x1b]0;\u{2733} Export orders\x07".as_bytes());
        assert_eq!(parser.callbacks().working(), Some(false), "it stopped: no spinner");
    }

    #[test]
    fn a_spinner_left_behind_goes_stale() {
        let mut title = Title::default();
        title.set("\u{2802} Export orders".into());
        title.spun_at = Some(Instant::now() - STALE_SPINNER);
        assert_eq!(title.working(), Some(false));
    }
}
