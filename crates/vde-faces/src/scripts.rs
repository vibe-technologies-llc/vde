use serde::{Deserialize, Serialize};
use unicode_script::{Script as UnicodeScript, UnicodeScript as _};

use crate::words;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Codepoints {
    ascii: u128,
    ranges: Vec<(u32, u32)>,
}

impl Codepoints {
    pub fn from_sorted(codepoints: impl IntoIterator<Item = u32>) -> Self {
        let mut sorted: Vec<u32> = codepoints
            .into_iter()
            .filter(|cp| char::from_u32(*cp).is_some())
            .collect();

        sorted.sort_unstable();
        sorted.dedup();

        let mut ascii = 0_u128;
        let mut ranges: Vec<(u32, u32)> = Vec::new();

        for cp in sorted {
            if cp < 128 {
                ascii |= 1_u128 << cp;
            }

            if let Some(last) = ranges.last_mut()
                && cp == last.1 + 1
            {
                last.1 = cp;
            } else {
                ranges.push((cp, cp));
            }
        }

        Self { ascii, ranges }
    }

    pub fn union_with(&mut self, other: &Self) {
        if other.ranges.is_empty() {
            return;
        }

        if self.ranges.is_empty() {
            *self = other.clone();
            return;
        }

        self.ascii |= other.ascii;

        let mut merged: Vec<(u32, u32)> =
            Vec::with_capacity(self.ranges.len() + other.ranges.len());
        let mut left = self.ranges.iter().copied().peekable();
        let mut right = other.ranges.iter().copied().peekable();

        let mut push_range = |next: (u32, u32)| {
            if let Some(last) = merged.last_mut()
                && next.0 <= last.1.saturating_add(1)
            {
                last.1 = last.1.max(next.1);
            } else {
                merged.push(next);
            }
        };

        loop {
            match (left.peek(), right.peek()) {
                (Some(&a), Some(&b)) => {
                    if a.0 <= b.0 {
                        push_range(a);
                        left.next();
                    } else {
                        push_range(b);
                        right.next();
                    }
                }

                (Some(&a), None) => {
                    push_range(a);
                    left.next();
                }

                (None, Some(&b)) => {
                    push_range(b);
                    right.next();
                }

                (None, None) => break,
            }
        }

        self.ranges = merged;
    }

    pub fn contains(&self, ch: char) -> bool {
        let cp = ch as u32;

        if cp < 128 {
            return (self.ascii & (1_u128 << cp)) != 0;
        }

        let idx = self.ranges.partition_point(|&(start, _)| start <= cp);

        idx > 0 && cp <= self.ranges[idx - 1].1
    }

    pub fn covers_text(&self, text: &str) -> bool {
        text.chars()
            .filter(|ch| !is_ignored_for_coverage(*ch))
            .all(|ch| self.contains(ch))
    }

    pub fn len(&self) -> usize {
        self.ranges
            .iter()
            .map(|&(start, end)| (end - start) as usize + 1)
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub fn ranges(&self) -> &[(u32, u32)] {
        &self.ranges
    }

    pub fn is_valid(&self) -> bool {
        let mut prev_end: Option<u32> = None;
        let mut expected_ascii = 0_u128;

        for &(start, end) in &self.ranges {
            if start > end || end > 0x10_FFFF {
                return false;
            }

            if start <= 0xDFFF && end >= 0xD800 {
                return false;
            }

            if let Some(prev) = prev_end
                && start <= prev
            {
                return false;
            }

            if start < 128 {
                let top = end.min(127);

                for cp in start..=top {
                    expected_ascii |= 1_u128 << cp;
                }
            }

            prev_end = Some(end);
        }

        self.ascii == expected_ascii
    }

    #[cfg(test)]
    pub(crate) fn from_raw_parts(ascii: u128, ranges: Vec<(u32, u32)>) -> Self {
        Self { ascii, ranges }
    }

    pub fn iter(&self) -> impl Iterator<Item = char> + '_ {
        self.ranges
            .iter()
            .flat_map(|&(start, end)| (start..=end).filter_map(char::from_u32))
    }
}

const fn is_ignored_for_coverage(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || matches!(
            ch,
            '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0020}'..='\u{e007f}'
        )
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum Script {
    Latin,
    Greek,
    Cyrillic,
    Arabic,
    Hebrew,
    Devanagari,
    Bengali,
    Gurmukhi,
    Gujarati,
    Oriya,
    Tamil,
    Telugu,
    Kannada,
    Malayalam,
    Sinhala,
    Thai,
    Lao,
    Tibetan,
    Myanmar,
    Georgian,
    Armenian,
    Ethiopic,
    Cherokee,
    Khmer,
    Japanese,
    Korean,
    Chinese,
}

impl Script {
    pub fn name(self) -> &'static str {
        match self {
            Self::Latin => words::script_latin(),
            Self::Greek => words::script_greek(),
            Self::Cyrillic => words::script_cyrillic(),
            Self::Arabic => words::script_arabic(),
            Self::Hebrew => words::script_hebrew(),
            Self::Devanagari => words::script_devanagari(),
            Self::Bengali => words::script_bengali(),
            Self::Gurmukhi => words::script_gurmukhi(),
            Self::Gujarati => words::script_gujarati(),
            Self::Oriya => words::script_oriya(),
            Self::Tamil => words::script_tamil(),
            Self::Telugu => words::script_telugu(),
            Self::Kannada => words::script_kannada(),
            Self::Malayalam => words::script_malayalam(),
            Self::Sinhala => words::script_sinhala(),
            Self::Thai => words::script_thai(),
            Self::Lao => words::script_lao(),
            Self::Tibetan => words::script_tibetan(),
            Self::Myanmar => words::script_myanmar(),
            Self::Georgian => words::script_georgian(),
            Self::Armenian => words::script_armenian(),
            Self::Ethiopic => words::script_ethiopic(),
            Self::Cherokee => words::script_cherokee(),
            Self::Khmer => words::script_khmer(),
            Self::Japanese => words::script_japanese(),
            Self::Korean => words::script_korean(),
            Self::Chinese => words::script_chinese(),
        }
    }
}

struct ScriptRequirement {
    script: Script,
    sample: &'static str,
    minimum: usize,
}

const REQUIREMENTS: &[ScriptRequirement] = &[
    ScriptRequirement {
        script: Script::Latin,
        sample: "abcdefghijklmnopqrstuvwxyz",
        minimum: 24,
    },
    ScriptRequirement {
        script: Script::Greek,
        sample: "αβγδεζηθικλμνξοπρστυφχψω",
        minimum: 20,
    },
    ScriptRequirement {
        script: Script::Cyrillic,
        sample: "абвгдежзийклмнопрстуфхцчшщъыьэюя",
        minimum: 28,
    },
    ScriptRequirement {
        script: Script::Arabic,
        sample: "ابتثجحخدذرزسشصضطظعغفقكلمنهوي",
        minimum: 24,
    },
    ScriptRequirement {
        script: Script::Hebrew,
        sample: "אבגדהוזחטיכלמנסעפצקרשת",
        minimum: 20,
    },
    ScriptRequirement {
        script: Script::Devanagari,
        sample: "अआइईउऊएऐओऔकखगघचछजझटठडढणतथदधनपफबभमयरलवशषसह",
        minimum: 34,
    },
    ScriptRequirement {
        script: Script::Bengali,
        sample: "অআইঈউঊএঐওঔকখগঘচছজঝটঠডঢণতথদধনপফবভমযরলশষসহ",
        minimum: 32,
    },
    ScriptRequirement {
        script: Script::Gurmukhi,
        sample: "ਅਆਇਈਉਊਏਐਓਔਕਖਗਘਚਛਜਝਟਠਡਢਣਤਥਦਧਨਪਫਬਭਮਯਰਲਵਸਹ",
        minimum: 32,
    },
    ScriptRequirement {
        script: Script::Gujarati,
        sample: "અઆઇઈઉઊએઐઓઔકખગઘચછજઝટઠડઢણતથદધનપફબભમયરલવશષસહ",
        minimum: 32,
    },
    ScriptRequirement {
        script: Script::Oriya,
        sample: "ଅଆଇଈଉଊଏଐଓଔକଖଗଘଚଛଜଝଟଠଡଢଣତଥଦଧନପଫବଭମଯରଲଶଷସହ",
        minimum: 32,
    },
    ScriptRequirement {
        script: Script::Tamil,
        sample: "அஆஇஈஉஊஎஏஐஒஓஔகஙசஞடணதநபமயரலவழளறன",
        minimum: 26,
    },
    ScriptRequirement {
        script: Script::Telugu,
        sample: "అఆఇఈఉఊఎఏఐఒఓఔకఖగఘచఛజఝటఠడఢణతథదధనపఫబభమయరలవశషసహ",
        minimum: 34,
    },
    ScriptRequirement {
        script: Script::Kannada,
        sample: "ಅಆಇಈಉಊಎಏಐಒಓಔಕಖಗಘಚಛಜಝಟಠಡಢಣತಥದಧನಪಫಬಭಮಯರಲವಶಷಸಹ",
        minimum: 34,
    },
    ScriptRequirement {
        script: Script::Malayalam,
        sample: "അആഇഈഉഊഎഏഐഒഓഔകഖഗഘചഛജഝടഠഡഢണതഥദധനപഫബഭമയരലവശഷസഹ",
        minimum: 34,
    },
    ScriptRequirement {
        script: Script::Sinhala,
        sample: "අආඇඈඉඊඋඌඑඒඔඕකගචජටඩණතදනපබමයරලවසහ",
        minimum: 26,
    },
    ScriptRequirement {
        script: Script::Thai,
        sample: "กขคงจฉชซฌญฎฏฐฑฒณดตถทธนบปผฝพฟภมยรลวศษสหฬอฮ",
        minimum: 34,
    },
    ScriptRequirement {
        script: Script::Lao,
        sample: "ກຂຄງຈສຊຍດຕຖທນບປຜຝພຟມຢຣລວຫອຮ",
        minimum: 22,
    },
    ScriptRequirement {
        script: Script::Tibetan,
        sample: "ཀཁགངཅཆཇཉཏཐདནཔཕབམཙཚཛཝཞཟའཡརལཤསཧཨ",
        minimum: 24,
    },
    ScriptRequirement {
        script: Script::Myanmar,
        sample: "ကခဂဃငစဆဇဈညဋဌဍဎဏတထဒဓနပဖဗဘမယရလဝသဟဠအ",
        minimum: 26,
    },
    ScriptRequirement {
        script: Script::Georgian,
        sample: "აბგდევზთიკლმნოპჟრსტუფქღყშჩცძწჭხჯჰ",
        minimum: 28,
    },
    ScriptRequirement {
        script: Script::Armenian,
        sample: "աբգդեզէըթժիլխծկհձղճմյնշոչպջռսվտրցւփքօֆ",
        minimum: 30,
    },
    ScriptRequirement {
        script: Script::Ethiopic,
        sample: "ሀለሐመሠረሰሸቀበተቸኀነኘአከወዐዘዠየደጀገጠጨጰጸፀፈፐ",
        minimum: 26,
    },
    ScriptRequirement {
        script: Script::Cherokee,
        sample: "ᎠᎡᎢᎣᎤᎥᎦᎧᎨᎩᎪᎫᎬᎭᎮᎯᎰᎱᎲᎳᎴᎵᎶᎷᎸᎹᎺᎻᎼᎽ",
        minimum: 24,
    },
    ScriptRequirement {
        script: Script::Khmer,
        sample: "កខគឃងចឆជឈញដឋឌឍណតថទធនបផពភមយរលវសហឡអ",
        minimum: 26,
    },
];

const HIRAGANA_SAMPLE: &str =
    "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをん";
const KATAKANA_SAMPLE: &str =
    "アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン";
const HANGUL_MIN_SYLLABLES: usize = 500;
const HAN_MIN_IDEOGRAPHS: usize = 500;

pub(crate) fn detect_scripts(codepoints: &Codepoints) -> Vec<Script> {
    let mut found = Vec::new();

    for req in REQUIREMENTS {
        let matched = req
            .sample
            .chars()
            .filter(|ch| codepoints.contains(*ch))
            .count();

        if matched >= req.minimum {
            found.push(req.script);
        }
    }

    let hiragana = HIRAGANA_SAMPLE
        .chars()
        .filter(|ch| codepoints.contains(*ch))
        .count();
    let katakana = KATAKANA_SAMPLE
        .chars()
        .filter(|ch| codepoints.contains(*ch))
        .count();

    if hiragana >= 40 && katakana >= 40 {
        found.push(Script::Japanese);
    }

    let mut hangul_count = 0_usize;
    let mut han_count = 0_usize;

    for &(start, end) in codepoints.ranges() {
        let overlap = |lo: u32, hi: u32| -> usize {
            let a = start.max(lo);
            let b = end.min(hi);

            if a <= b { (b - a) as usize + 1 } else { 0 }
        };

        hangul_count += overlap(0xAC00, 0xD7A3);
        han_count += overlap(0x4E00, 0x9FFF) + overlap(0x3400, 0x4DBF);
    }

    if hangul_count >= HANGUL_MIN_SYLLABLES {
        found.push(Script::Korean);
    }

    if han_count >= HAN_MIN_IDEOGRAPHS {
        found.push(Script::Chinese);
    }

    if found.is_empty() && !codepoints.is_empty() {
        let mut latin_upper = 0_usize;

        for ch in 'A'..='Z' {
            if codepoints.contains(ch) {
                latin_upper += 1;
            }
        }

        if latin_upper >= 24 {
            found.push(Script::Latin);
        } else {
            let mut greek_upper = 0_usize;

            for ch in 'Α'..='Ω' {
                if ch.script() == UnicodeScript::Greek && codepoints.contains(ch) {
                    greek_upper += 1;
                }
            }

            if greek_upper >= 20 {
                found.push(Script::Greek);
            }
        }
    }

    found
}
