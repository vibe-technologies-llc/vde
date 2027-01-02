use std::collections::{HashSet, VecDeque};

use vde_core::Rect;
use vde_input::Keys;

const PHYSICAL_ORDER: [u16; 26] = [
    33, 36, 32, 37, 31, 38, 30, 34, 35, 19, 22, 18, 23, 17, 24, 16, 25, 20, 21, 47, 49, 46, 50, 45,
    48, 44,
];

const FALLBACK_ALPHABET: [char; 26] = [
    'f', 'j', 'd', 'k', 's', 'l', 'a', 'g', 'h', 'r', 'u', 'e', 'i', 'w', 'o', 'q', 'p', 't', 'y',
    'v', 'n', 'c', 'm', 'x', 'b', 'z',
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assigned {
    pub target: u32,
    pub area: Rect,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct LetterPool {
    alphabet: Vec<char>,
    assigned: Vec<Assigned>,
    used: HashSet<String>,
    free: VecDeque<String>,
}

pub fn alphabet_from(keys: &Keys) -> Vec<char> {
    let mut letters = Vec::with_capacity(PHYSICAL_ORDER.len());

    for code in PHYSICAL_ORDER {
        let (_, symbol) = keys.symbol_of(code, 0);

        if let Some(letter) = char::from_u32(symbol)
            .filter(|letter| letter.is_alphabetic())
            .and_then(|letter| letter.to_lowercase().next())
            && !letters.contains(&letter)
        {
            letters.push(letter);
        }
    }

    if letters.len() >= 2 {
        letters
    } else {
        FALLBACK_ALPHABET.to_vec()
    }
}

pub fn letter_of_code(keys: &Keys, code: u16) -> Option<char> {
    let (_, symbol) = keys.symbol_of(code, 0);

    char::from_u32(symbol)
        .filter(|letter| letter.is_alphabetic())
        .and_then(|letter| letter.to_lowercase().next())
}

impl LetterPool {
    pub fn new(alphabet: Vec<char>) -> Self {
        let alphabet = if alphabet.len() >= 2 {
            alphabet
        } else {
            FALLBACK_ALPHABET.to_vec()
        };

        Self {
            alphabet,
            assigned: Vec::new(),
            used: HashSet::new(),
            free: VecDeque::new(),
        }
    }

    pub fn assigned(&self) -> &[Assigned] {
        &self.assigned
    }

    pub fn extend(&mut self, targets: &[(u32, Rect)], window: Rect) {
        if targets.is_empty() {
            return;
        }

        let mut ordered: Vec<(u32, Rect)> = targets
            .iter()
            .copied()
            .filter(|(id, _)| !self.assigned.iter().any(|known| known.target == *id))
            .collect();

        if ordered.is_empty() {
            return;
        }

        let center_x = i64::from(window.origin.x) + i64::from(window.size.width) / 2;
        let center_y = i64::from(window.origin.y) + i64::from(window.size.height) / 2;

        ordered.sort_by_key(|(_, rect)| {
            let rx = i64::from(rect.origin.x) + i64::from(rect.size.width) / 2;
            let ry = i64::from(rect.origin.y) + i64::from(rect.size.height) / 2;
            let dx = rx - center_x;
            let dy = ry - center_y;

            (dx * dx + dy * dy, rect.origin.y, rect.origin.x)
        });

        if self.assigned.is_empty() {
            let length = min_length(ordered.len(), self.alphabet.len());
            let mut codes = codes_of_length(&self.alphabet, length);

            for (target, area) in ordered {
                if let Some(label) = codes.pop_front() {
                    self.used.insert(label.clone());
                    self.assigned.push(Assigned {
                        target,
                        area,
                        label,
                    });
                }
            }

            self.free = codes;
            return;
        }

        let needed = ordered.len();

        while self.free.len() < needed {
            let Some(prefix) = self.free.pop_back() else {
                break;
            };

            for &letter in &self.alphabet {
                let mut next = String::with_capacity(prefix.len() + letter.len_utf8());

                next.push_str(&prefix);
                next.push(letter);
                self.free.push_back(next);
            }
        }

        for (target, area) in ordered {
            let Some(label) = self.free.pop_front() else {
                break;
            };

            self.used.insert(label.clone());
            self.assigned.push(Assigned {
                target,
                area,
                label,
            });
        }
    }
}

fn min_length(count: usize, radix: usize) -> usize {
    let mut length = 1;
    let mut capacity = radix;

    while capacity < count {
        length += 1;
        capacity = capacity.saturating_mul(radix);
    }

    length
}

fn codes_of_length(alphabet: &[char], length: usize) -> VecDeque<String> {
    if length == 1 {
        return alphabet.iter().map(|letter| letter.to_string()).collect();
    }

    if length == 2 {
        let mut pairs = Vec::with_capacity(alphabet.len() * alphabet.len());

        for (a_idx, &a) in alphabet.iter().enumerate() {
            for (b_idx, &b) in alphabet.iter().enumerate() {
                pairs.push((a_idx + b_idx, a_idx.max(b_idx), a_idx, b_idx, a, b));
            }
        }

        pairs.sort_unstable_by_key(|&(sum, max, a_idx, b_idx, ..)| (sum, max, a_idx, b_idx));

        return pairs
            .into_iter()
            .map(|(.., a, b)| {
                let mut label = String::with_capacity(a.len_utf8() + b.len_utf8());

                label.push(a);
                label.push(b);
                label
            })
            .collect();
    }

    let mut triples = Vec::with_capacity(alphabet.len().saturating_mul(alphabet.len()));

    for (a_idx, &a) in alphabet.iter().enumerate() {
        for (b_idx, &b) in alphabet.iter().enumerate() {
            for (c_idx, &c) in alphabet.iter().enumerate() {
                triples.push((
                    a_idx + b_idx + c_idx,
                    a_idx.max(b_idx).max(c_idx),
                    a_idx,
                    b_idx,
                    c_idx,
                    a,
                    b,
                    c,
                ));
            }
        }
    }

    triples.sort_unstable_by_key(|&(sum, max, a, b, c, ..)| (sum, max, a, b, c));

    triples
        .into_iter()
        .map(|(.., a, b, c)| {
            let mut label = String::with_capacity(a.len_utf8() + b.len_utf8() + c.len_utf8());

            label.push(a);
            label.push(b);
            label.push(c);
            label
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_core::Rect;
    use vde_input::Keys;

    use super::{FALLBACK_ALPHABET, LetterPool, alphabet_from};

    fn assert_prefix_free(pool: &LetterPool) {
        let labels: Vec<&str> = pool.assigned().iter().map(|a| a.label.as_str()).collect();

        for (i, a) in labels.iter().enumerate() {
            assert!(!a.is_empty());

            for (j, b) in labels.iter().enumerate() {
                if i != j {
                    assert!(!b.starts_with(a), "{a:?} is a prefix of {b:?}");
                }
            }
        }
    }

    fn grid_targets(count: usize) -> Vec<(u32, Rect)> {
        (0..count)
            .map(|i| {
                let x = (i % 20) as i32 * 40;
                let y = (i / 20) as i32 * 30;

                (i as u32 + 1, Rect::new(x, y, 32, 24))
            })
            .collect()
    }

    #[test]
    fn assigns_prefix_free_codes_for_1_26_27_and_700_targets() {
        let window = Rect::new(0, 0, 800, 600);

        for (count, expected_len) in [(1, 1), (26, 1), (27, 2), (700, 3)] {
            let mut pool = LetterPool::new(FALLBACK_ALPHABET.to_vec());

            pool.extend(&grid_targets(count), window);

            assert_eq!(pool.assigned().len(), count);
            assert!(
                pool.assigned()
                    .iter()
                    .all(|a| a.label.chars().count() == expected_len),
                "count={count}"
            );

            assert_prefix_free(&pool);
        }
    }

    #[test]
    fn same_window_gives_the_same_letters_again_and_easiest_near_center() {
        let window = Rect::new(0, 0, 800, 600);
        let targets = vec![
            (1, Rect::new(10, 10, 40, 20)),
            (2, Rect::new(380, 290, 40, 20)),
            (3, Rect::new(700, 550, 40, 20)),
        ];
        let mut first = LetterPool::new(FALLBACK_ALPHABET.to_vec());
        let mut second = LetterPool::new(FALLBACK_ALPHABET.to_vec());

        first.extend(&targets, window);
        second.extend(&[targets[2], targets[0], targets[1]], window);

        assert_eq!(first.assigned(), second.assigned());
        assert_eq!(first.assigned()[0].target, 2);
        assert_eq!(first.assigned()[0].label, "f");
    }

    #[test]
    fn uses_the_home_row_of_several_layouts_including_non_latin() {
        let qwerty = alphabet_from(&Keys::of(Some("us"), "", &[]));
        let colemak = alphabet_from(&Keys::of(Some("us"), "colemak", &[]));
        let dvorak = alphabet_from(&Keys::of(Some("us"), "dvorak", &[]));
        let greek = alphabet_from(&Keys::of(Some("gr"), "", &[]));
        let arabic = alphabet_from(&Keys::of(Some("ara"), "", &[]));

        assert_eq!(&qwerty[..4], &['f', 'j', 'd', 'k']);
        assert_eq!(&colemak[..4], &['t', 'n', 's', 'e']);
        assert_eq!(&dvorak[..4], &['u', 'h', 'e', 't']);
        assert!(greek.iter().all(|c| !c.is_ascii_alphabetic()));
        assert!(greek.len() >= 20);
        assert!(arabic.iter().all(|c| !c.is_ascii_alphabetic()));
        assert!(arabic.len() >= 20);
    }

    #[test]
    fn late_targets_join_without_changing_letters_already_shown() {
        let window = Rect::new(0, 0, 800, 600);
        let mut pool = LetterPool::new(FALLBACK_ALPHABET.to_vec());

        let first_batch = grid_targets(20);

        pool.extend(&first_batch, window);

        let before = pool.assigned().to_vec();

        let second_batch: Vec<(u32, Rect)> = (20..60)
            .map(|i| (i as u32 + 1, Rect::new((i % 10) * 50, 400, 32, 24)))
            .collect();

        pool.extend(&second_batch, window);

        assert_eq!(&pool.assigned()[..20], before.as_slice());
        assert_eq!(pool.assigned().len(), 60);

        assert_prefix_free(&pool);
    }
}
