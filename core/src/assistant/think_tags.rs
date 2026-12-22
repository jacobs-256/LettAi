//! `<think>` and `<thinking>` blocks some models write into the answer itself.
//! Those blocks are reasoning, not the reply. Tags may arrive split across
//! stream chunks; an unclosed one swallows the rest of the segment.

const OPEN_THINKING: &[u8] = b"<thinking>";
const CLOSE_THINKING: &str = "</thinking>";
const OPEN_THINK: &[u8] = b"<think>";
const CLOSE_THINK: &str = "</think>";

/// One piece of model text, already classified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    Answer(String),
    Thought(String),
}

/// Streaming split of answer text and inline thinking tags.
#[derive(Default)]
pub(crate) struct ThinkTags {
    buf: String,
    /// Close tag of the block currently open.
    close: Option<&'static str>,
}

impl ThinkTags {
    pub(crate) fn push(&mut self, delta: &str) -> Vec<Piece> {
        self.buf.push_str(delta);
        self.drain(false)
    }

    /// Flushes the buffer. An unclosed block is thinking; a partial tag that
    /// never completed is ordinary text.
    pub(crate) fn finish(&mut self) -> Vec<Piece> {
        self.drain(true)
    }

    fn drain(&mut self, finish: bool) -> Vec<Piece> {
        let mut out = Vec::new();
        loop {
            if let Some(close) = self.close {
                if let Some(at) = find_tag(&self.buf, close) {
                    let thought = self.buf[..at].to_owned();
                    self.buf.drain(..at + close.len());
                    self.close = None;
                    push(&mut out, Piece::Thought(thought));
                    continue;
                }
                if finish {
                    push(&mut out, Piece::Thought(std::mem::take(&mut self.buf)));
                    self.close = None;
                    break;
                }
                let keep = prefix_len(&self.buf, &[close.as_bytes()]);
                emit_head(&mut self.buf, keep, &mut out, true);
                break;
            }
            if let Some((at, len, close)) = find_open(&self.buf) {
                let answer = self.buf[..at].to_owned();
                self.buf.drain(..at + len);
                self.close = Some(close);
                push(&mut out, Piece::Answer(answer));
                continue;
            }
            if finish {
                push(&mut out, Piece::Answer(std::mem::take(&mut self.buf)));
                break;
            }
            let keep = prefix_len(&self.buf, &[OPEN_THINKING, OPEN_THINK]);
            emit_head(&mut self.buf, keep, &mut out, false);
            break;
        }
        out
    }
}

fn push(out: &mut Vec<Piece>, piece: Piece) {
    let empty = match &piece {
        Piece::Answer(text) | Piece::Thought(text) => text.is_empty(),
    };
    if !empty {
        out.push(piece);
    }
}

/// Emits `buf` except its last `keep` bytes. `thought` chooses the piece kind.
fn emit_head(buf: &mut String, keep: usize, out: &mut Vec<Piece>, thought: bool) {
    let emit = buf.len() - keep;
    if emit == 0 {
        return;
    }
    debug_assert!(buf.is_char_boundary(emit));
    let text = buf[..emit].to_owned();
    buf.drain(..emit);
    push(
        out,
        if thought {
            Piece::Thought(text)
        } else {
            Piece::Answer(text)
        },
    );
}

fn find_open(buf: &str) -> Option<(usize, usize, &'static str)> {
    let bytes = buf.as_bytes();
    bytes.iter().enumerate().find_map(|(index, byte)| {
        if *byte != b'<' {
            return None;
        }
        match_open(&bytes[index..]).map(|(len, close)| (index, len, close))
    })
}

fn match_open(bytes: &[u8]) -> Option<(usize, &'static str)> {
    if starts_with(bytes, OPEN_THINKING) {
        Some((OPEN_THINKING.len(), CLOSE_THINKING))
    } else if starts_with(bytes, OPEN_THINK) {
        Some((OPEN_THINK.len(), CLOSE_THINK))
    } else {
        None
    }
}

fn starts_with(hay: &[u8], needle: &[u8]) -> bool {
    hay.len() >= needle.len() && hay[..needle.len()].eq_ignore_ascii_case(needle)
}

fn find_tag(hay: &str, tag: &str) -> Option<usize> {
    let hay = hay.as_bytes();
    let tag = tag.as_bytes();
    if tag.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - tag.len())
        .find(|&index| hay[index..index + tag.len()].eq_ignore_ascii_case(tag))
}

/// Longest suffix of `buf` that is a proper prefix of one of `tags`.
fn prefix_len(buf: &str, tags: &[&[u8]]) -> usize {
    let bytes = buf.as_bytes();
    let max = tags.iter().map(|tag| tag.len()).max().unwrap_or(0);
    for len in (1..=bytes.len().min(max)).rev() {
        let start = bytes.len() - len;
        if !buf.is_char_boundary(start) {
            continue;
        }
        let suffix = &bytes[start..];
        let incomplete = tags.iter().any(|tag| {
            suffix.len() < tag.len() && tag[..suffix.len()].eq_ignore_ascii_case(suffix)
        });
        if incomplete {
            return len;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(pieces: &[Piece]) -> Vec<(&str, &str)> {
        pieces
            .iter()
            .map(|piece| match piece {
                Piece::Answer(text) => ("answer", text.as_str()),
                Piece::Thought(text) => ("thought", text.as_str()),
            })
            .collect()
    }

    fn all(input: &str) -> Vec<Piece> {
        let mut tags = ThinkTags::default();
        let mut out = tags.push(input);
        out.extend(tags.finish());
        out
    }

    #[test]
    fn plain_text_is_the_answer() {
        assert_eq!(joined(&all("只有这一张。")), [("answer", "只有这一张。")]);
        assert_eq!(
            joined(&all("1 < 2 and <b>bold</b>")),
            [("answer", "1 < 2 and <b>bold</b>")]
        );
    }

    #[test]
    fn both_tags_leave_the_answer_and_keep_the_thought() {
        assert_eq!(
            joined(&all("<thinking>先看附件</thinking>只有这一张。")),
            [("thought", "先看附件"), ("answer", "只有这一张。")]
        );
        assert_eq!(
            joined(&all("前<think>hmm</think>后")),
            [("answer", "前"), ("thought", "hmm"), ("answer", "后")]
        );
        assert_eq!(
            joined(&all("<THINKING>先</ThInKiNg>好")),
            [("thought", "先"), ("answer", "好")]
        );
    }

    #[test]
    fn a_shorter_tag_is_not_eaten_by_the_longer_one() {
        assert_eq!(
            joined(&all("<think>a</think><thinking>b</thinking>c")),
            [("thought", "a"), ("thought", "b"), ("answer", "c")]
        );
    }

    #[test]
    fn an_unclosed_block_swallows_the_rest() {
        assert_eq!(joined(&all("<thinking>还在想")), [("thought", "还在想")]);
        assert_eq!(
            joined(&all("看过<think>没有结尾")),
            [("answer", "看过"), ("thought", "没有结尾")]
        );
    }

    #[test]
    fn tags_split_across_chunks_stay_out_of_the_answer() {
        let mut tags = ThinkTags::default();
        let mut out = Vec::new();
        for chunk in ["只有", "<thin", "king>附件", " id</think", "ing>这一张。"] {
            out.extend(tags.push(chunk));
        }
        out.extend(tags.finish());
        // A close tag split across chunks emits the thought in more than one piece.
        // The open stretch concatenates them.
        assert_eq!(
            joined(&out),
            [
                ("answer", "只有"),
                ("thought", "附件"),
                ("thought", " id"),
                ("answer", "这一张。")
            ]
        );
        // A held prefix that is not a tag is text once the next bytes arrive.
        let mut tags = ThinkTags::default();
        let mut out = tags.push("见 <thi");
        assert_eq!(joined(&out), [("answer", "见 ")]);
        out = tags.push("n more");
        out.extend(tags.finish());
        assert_eq!(joined(&out), [("answer", "<thin more")]);
    }

    #[test]
    fn empty_tags_add_nothing() {
        assert_eq!(joined(&all("<thinking></thinking>好")), [("answer", "好")]);
        assert!(all("<think></think>").is_empty());
    }
}
