use symspell::{AsciiStringStrategy, SymSpell, Verbosity};

const FREQ_DICT: &str = include_str!("../assets/en_freq_15k.txt");

pub struct Suggester {
    symspell: SymSpell<AsciiStringStrategy>,
    /// `(lowercase_word, frequency)` sorted descending by frequency for instant prefix completion.
    words: Vec<(&'static str, u64)>,
}

impl Suggester {
    pub fn new() -> Self {
        let mut symspell: SymSpell<AsciiStringStrategy> = SymSpell::default();
        let mut words = Vec::with_capacity(15_000);
        for line in FREQ_DICT.lines() {
            let mut parts = line.split_whitespace();
            let (Some(word), Some(count_str)) = (parts.next(), parts.next()) else {
                continue;
            };
            let Ok(count) = count_str.parse::<u64>() else {
                continue;
            };
            symspell.load_dictionary_line(line, 0, 1, " ");
            words.push((word, count));
        }
        Self { symspell, words }
    }

    pub fn suggest(&self, prefix: &str, max: usize) -> Vec<String> {
        let trimmed = prefix.trim();
        if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_ascii_alphabetic() || c == '\'') {
            return Vec::new();
        }
        let low = trimmed.to_ascii_lowercase();
        let all_upper = trimmed.len() > 1 && trimmed.chars().all(|c| c.is_ascii_uppercase());
        let first_upper = trimmed
            .chars()
            .next()
            .map_or(false, |c| c.is_ascii_uppercase());

        let mut results: Vec<String> = Vec::with_capacity(max);
        let push_unique = |out: &mut Vec<String>, cand: &str| {
            let formatted = if all_upper {
                cand.to_ascii_uppercase()
            } else if first_upper {
                let mut cs = cand.chars();
                match cs.next() {
                    Some(c) => format!("{}{}", c.to_ascii_uppercase(), cs.as_str()),
                    None => String::new(),
                }
            } else {
                cand.to_string()
            };
            if !formatted.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&formatted)) {
                out.push(formatted);
            }
        };

        // 1. Exact prefix completions ranked by frequency (most useful while typing).
        for &(w, _) in &self.words {
            if w.starts_with(&low) && w.len() >= low.len() {
                push_unique(&mut results, w);
                if results.len() >= max {
                    return results;
                }
            }
        }

        // 2. SymSpell fuzzy matches for typo correction (edit distance <= 2).
        if low.len() >= 2 {
            for s in self.symspell.lookup(&low, Verbosity::Top, 2) {
                push_unique(&mut results, &s.term);
                if results.len() >= max {
                    break;
                }
            }
            if results.len() < max {
                for s in self.symspell.lookup(&low, Verbosity::Closest, 2) {
                    push_unique(&mut results, &s.term);
                    if results.len() >= max {
                        break;
                    }
                }
            }
        }

        results
    }
}

/// Extracts the active trailing ASCII word from surrounding text or typed buffer.
pub fn current_word_prefix(text: &str) -> String {
    let mut chars: Vec<char> = Vec::new();
    for ch in text.chars().rev() {
        if ch.is_ascii_alphabetic() || ch == '\'' {
            chars.push(ch);
        } else {
            break;
        }
    }
    chars.reverse();
    chars.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_word_prefix() {
        assert_eq!(current_word_prefix("hello wor"), "wor");
        assert_eq!(current_word_prefix("hello "), "");
        assert_eq!(current_word_prefix("don't"), "don't");
    }

    #[test]
    fn suggests_prefix_and_typo_fixes() {
        let s = Suggester::new();
        let top = s.suggest("comp", 3);
        assert!(!top.is_empty());
        assert!(top.iter().any(|w| w.starts_with("comp")));

        let cap = s.suggest("Hel", 3);
        assert!(cap.iter().all(|w| w.starts_with('H')));

        let typo = s.suggest("tehg", 3);
        assert!(!typo.is_empty());
    }
}
