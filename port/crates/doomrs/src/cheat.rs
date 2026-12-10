//! Cheat sequences (m_cheat.c).

/// `cheatseq_t`.
#[derive(Clone, Debug)]
pub struct CheatSeq {
    sequence: &'static [u8],
    parameter_chars: usize,
    chars_read: usize,
    param_chars_read: usize,
    parameter_buf: [u8; 5],
}

impl CheatSeq {
    /// `CHEAT(value, parameters)`.
    pub const fn new(sequence: &'static [u8], parameter_chars: usize) -> CheatSeq {
        CheatSeq { sequence, parameter_chars, chars_read: 0, param_chars_read: 0, parameter_buf: [0; 5] }
    }

    /// `cht_CheckCheat`: feeds one typed character; true when the whole
    /// sequence (and its parameters) has been typed.
    pub fn check(&mut self, key: u8) -> bool {
        let len = self.sequence.len();
        if self.chars_read < len {
            // still reading characters from the cheat code and verifying;
            // reset back to the beginning if a key is wrong
            if key == self.sequence[self.chars_read] {
                self.chars_read += 1;
            } else {
                self.chars_read = 0;
            }
            self.param_chars_read = 0;
        } else if self.param_chars_read < self.parameter_chars {
            // past the end of the sequence: entering parameters
            self.parameter_buf[self.param_chars_read] = key;
            self.param_chars_read += 1;
        }
        if self.chars_read >= len && self.param_chars_read >= self.parameter_chars {
            self.chars_read = 0;
            self.param_chars_read = 0;
            return true;
        }
        false
    }

    /// `cht_GetParam`.
    pub fn param(&self) -> &[u8] {
        &self.parameter_buf[..self.parameter_chars]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequences() {
        let mut c = CheatSeq::new(b"iddqd", 0);
        // A wrong key resets without being matched again as the first one.
        assert!(!b"iddiddqd".iter().any(|&k| c.check(k)));
        let hits: Vec<bool> = b"xiddqd".iter().map(|&k| c.check(k)).collect();
        assert_eq!(hits, [false, false, false, false, false, true]);
        let mut m = CheatSeq::new(b"idmus", 2);
        let hits: Vec<bool> = b"idmus12".iter().map(|&k| m.check(k)).collect();
        assert_eq!(hits.iter().filter(|&&h| h).count(), 1);
        assert!(hits[6]);
        assert_eq!(m.param(), b"12");
    }
}
