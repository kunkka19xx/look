//! Pinyin search for titles written in Chinese.
//!
//! Typing `weixin` or `wx` should find the title `微信` the same way `vsc`
//! finds `Visual Studio Code`. The conversion runs once per title when the
//! engine loads its candidates, never in the per-keystroke query loop.
//!
//! Full pinyin is concatenated without separators (`weixindushu`) so a query
//! typed as one word — the way pinyin input methods turn it into characters —
//! lines up with it. Initials keep one letter per syllable (`微信读书` → `wxds`).
//! Non-Han Latin letters and digits in the title keep their place in both
//! haystacks, so `微信 WeChat` still matches `wxwechat`, while a `.` before an
//! ASCII extension (`微信.pdf`) is preserved as a boundary so queries cannot
//! bleed into `.pdf`/`.md`. Syllable offsets let prefixed titles (`2026年报.pdf`,
//! `QQ音乐`) match their Han portion and 3+ letter full-pinyin queries reach
//! non-leading words (`weixin` → `企业微信`, `yinyue` → `网易云音乐`).
//!
//! The `pinyin` crate converts one character at a time from a single default
//! reading, which is wrong for a handful of very common words (`重庆` would be
//! `zhongqing`, `长沙` `zhangsha`, `音乐` `yinle`). [`POLYPHONE_OVERRIDES`]
//! corrects the ones that show up in app names, documents and folders.

use pinyin::ToPinyin;

/// Multi-Han full pinyin exact match (`weixin` == `微信`): stays below Latin
/// exact (`2_000`) in `look-matching`, while the engine grants the matching
/// `rank_score` exact+prefix bonus (`+700`) so a Chinese app (`2_800`) beats a
/// same-name Latin folder (`WeiXin`, `2_698`) while still trailing a same-kind
/// Latin app (`Weixin`, `2_920`).
const FULL_EXACT_SCORE: i64 = 1_880;
/// Single-Han full pinyin exact match (`cha` == `茶`, `ai` == `爱`): kept below
/// title substring matches (`1_200`) so a single-character Chinese folder never
/// outranks an English app prefix (`ChatGPT`) or substring (`OpenAI`).
const SINGLE_HAN_EXACT_SCORE: i64 = 1_100;
/// Full pinyin prefix match for 3+ letter queries (`wei` -> `微信`): stays
/// below literal title substring matches (`1_200`) so filenames containing a
/// short Latin token are not outranked by incidental pinyin prefixes.
const FULL_PREFIX_BASE: i64 = 1_050;
const FULL_PREFIX_FLOOR: i64 = 300;
/// Mid-title syllable-boundary full pinyin match for 3+ letter queries
/// (`weixin` -> `企业微信`, `yinyue` -> `网易云音乐`): below prefix matches
/// (`1_050`) so `微信` and `微信读书` always outrank `企业微信`.
const MID_FULL_BASE: i64 = 700;
const MID_FULL_FLOOR: i64 = 200;
/// Two-letter non-exact full prefixes (`sh` -> `视频`, `go` -> `工作`) match a
/// large share of Chinese titles, so keep them at the initials tier until a
/// third letter confirms full-pinyin intent.
const SHORT_FULL_PREFIX_BASE: i64 = 200;
/// Exact initials match (`wx` == `微信`, `txhy` == `腾讯会议`): high enough for
/// Chinese apps (`240 + app bias`) to lead, low enough that a Chinese folder
/// (`240`) does not bury English app acronyms (`wt` -> `Windows Terminal`,
/// `gc` -> `Google Chrome`, `vsc` -> `Visual Studio Code`) or filename
/// extensions (`md` -> `README.md`).
const INITIALS_EXACT_SCORE: i64 = 240;
const INITIALS_PREFIX_BASE: i64 = 180;
const INITIALS_PREFIX_FLOOR: i64 = 40;
/// One ASCII letter is too little to read as pinyin; wait for the second key.
pub const MIN_QUERY_CHARS: usize = 2;

/// Pinyin spellings of a title that contains at least one Han character.
///
/// `None` from [`PinyinTitle::from_text`] means the title has no Han text and
/// needs no pinyin haystack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinyinTitle {
    full: String,
    initials: String,
    /// Byte offsets in `full` where Han syllables (or polyphone phrases) begin.
    /// Non-empty because `from_text` returns `None` without Han text; index 0
    /// is the first Han character (`0` for Han-leading titles, `> 0` for titles
    /// like `2026年报.pdf` or `QQ音乐`).
    han_full_starts: Vec<usize>,
    /// Byte offset in `initials` where the first Han syllable begins.
    han_initials_start: usize,
    /// Number of Han characters converted (a 2-char polyphone override like
    /// `音乐` counts as 2 even though it records one boundary offset).
    han_char_count: usize,
}

impl PinyinTitle {
    /// Build pinyin haystacks for `text`, or `None` when `text` contains no
    /// character with a pinyin reading.
    ///
    /// `text` is expected to be search-normalized (lowercase). ASCII letters
    /// and digits are carried through verbatim; a `.` before an ASCII extension
    /// (`微信.pdf`) is kept as a boundary so queries cannot bleed into the
    /// extension, while other punctuation and whitespace are dropped. Non-ASCII
    /// pinyin vowels are folded to ASCII (`ü` → `v`, `ê` → `e`) so every
    /// haystack is pure ASCII.
    pub fn from_text(text: &str) -> Option<Self> {
        // Pure ASCII titles can never contain Han characters; bail out before
        // allocating haystacks or scanning the polyphone table.
        if text.is_ascii() {
            return None;
        }

        let mut full = String::with_capacity(text.len() * 2);
        let mut initials = String::with_capacity(text.len());
        let mut han_full_starts = Vec::new();
        let mut han_initials_start: Option<usize> = None;
        let mut han_char_count = 0usize;
        let mut i = 0;

        while i < text.len() {
            let b = text.as_bytes()[i];
            if b < 0x80 {
                i += 1;
                if b.is_ascii_alphanumeric() {
                    let lower = b.to_ascii_lowercase() as char;
                    full.push(lower);
                    initials.push(lower);
                } else if b == b'.'
                    && text
                        .as_bytes()
                        .get(i)
                        .is_some_and(u8::is_ascii_alphanumeric)
                {
                    full.push('.');
                    initials.push('.');
                }
                continue;
            }

            let rest = &text[i..];

            if let Some((phrase, phrase_full, phrase_initials)) = POLYPHONE_OVERRIDES
                .iter()
                .find(|(phrase, _, _)| rest.starts_with(phrase))
            {
                han_full_starts.push(full.len());
                han_initials_start.get_or_insert(initials.len());
                han_char_count += phrase.chars().count();
                full.push_str(phrase_full);
                initials.push_str(phrase_initials);
                i += phrase.len();
                continue;
            }

            let ch = rest.chars().next().unwrap();
            i += ch.len_utf8();

            if let Some(pinyin) = ch.to_pinyin() {
                han_full_starts.push(full.len());
                han_initials_start.get_or_insert(initials.len());
                han_char_count += 1;
                push_normalized_pinyin(&mut full, pinyin.plain());
                push_normalized_pinyin(&mut initials, pinyin.first_letter());
            }
        }

        let han_initials_start = han_initials_start?;
        Some(Self {
            full,
            initials,
            han_full_starts,
            han_initials_start,
            han_char_count,
        })
    }

    /// Concatenated full pinyin, e.g. `weixindushu`.
    pub fn full(&self) -> &str {
        &self.full
    }

    /// First letter of each syllable, e.g. `wxds`.
    pub fn initials(&self) -> &str {
        &self.initials
    }

    /// Whether `prepared_query` is a full exact pinyin match of a Han-leading
    /// title with at least two Han characters (`weixin` == `微信`, `yinyue` ==
    /// `音乐`). Used by the engine to grant the same exact+prefix rank bonus
    /// that Latin titles receive from `rank_score`, so a Chinese app outranks a
    /// same-name Latin folder (`WeiXin`). Single-Han titles stay excluded so a
    /// 1-char folder (`茶`, `爱`) cannot displace English app prefixes.
    pub fn is_multi_han_exact_full(&self, prepared_query: &str) -> bool {
        self.han_char_count >= 2
            && self.han_full_starts[0] == 0
            && self.full.len() == prepared_query.len()
            && matches_pinyin_prefix(&self.full, prepared_query)
    }
}

/// Append a `pinyin` crate syllable folded to pure ASCII lowercase: the crate
/// emits `lü`/`lüe`/`nü`/`nüe` and `ê`, which would otherwise never match an
/// ASCII query. `ü` becomes `v` (standard IME spelling), and
/// [`matches_pinyin_prefix`] also accepts `u` for `lv`/`nv`.
fn push_normalized_pinyin(out: &mut String, syllable: &str) {
    if syllable.is_ascii() {
        out.push_str(syllable);
        return;
    }

    for ch in syllable.chars() {
        match ch {
            'ü' => out.push('v'),
            'ê' => out.push('e'),
            _ => out.push(ch),
        }
    }
}

/// Turn a query into the form pinyin haystacks are matched against: ASCII
/// letters only, lowercased, with the separators people put between syllables
/// (`wei xin`, `wei'xin`, `wei-xin`) removed.
///
/// Returns `None` for anything that is not a pure-ASCII-letter query or is
/// shorter than [`MIN_QUERY_CHARS`]: Chinese, digits, regex or path characters
/// must never reach the pinyin path.
pub fn prepare_pinyin_query(query: &str) -> Option<String> {
    let trimmed = query.trim();
    let mut out = String::with_capacity(trimmed.len());
    let mut last_was_sep = false;

    for ch in trimmed.chars() {
        if ch.is_ascii_alphabetic() {
            out.push(ch.to_ascii_lowercase());
            last_was_sep = false;
        } else if ch.is_whitespace() || matches!(ch, '\'' | '’' | '-') {
            if out.is_empty() {
                return None;
            }
            last_was_sep = true;
        } else {
            return None;
        }
    }

    (!last_was_sep && out.len() >= MIN_QUERY_CHARS).then_some(out)
}

/// Best score for a prepared pinyin query against a title's pinyin haystacks.
///
/// Matches prefixes from the title start or its first Han character (for titles
/// like `2026年报.pdf` or `QQ音乐`), and for 3+ letter full-pinyin queries also
/// checks non-leading Han syllable boundaries (`weixin` → `企业微信`, `yinyue`
/// → `网易云音乐`). Initials stay prefix-only so 2-letter queries do not flood
/// results with mid-title hits.
pub fn pinyin_title_score(prepared_query: &str, title: &PinyinTitle) -> Option<i64> {
    if prepared_query.is_empty() {
        return None;
    }

    let first_han = title.han_full_starts[0];
    let multi_han = title.han_char_count >= 2;
    let full = score_full_prefix(prepared_query, &title.full, 0, multi_han)
        .max(if first_han > 0 {
            score_full_prefix(prepared_query, &title.full, first_han, multi_han)
        } else {
            None
        })
        .or_else(|| {
            if prepared_query.len() < 3 {
                return None;
            }
            title.han_full_starts[1..]
                .iter()
                .copied()
                .find(|&offset| matches_pinyin_prefix(&title.full[offset..], prepared_query))
                .map(|_| {
                    let extra = (title.full.len() as i64 - prepared_query.len() as i64).max(0);
                    (MID_FULL_BASE - extra).max(MID_FULL_FLOOR)
                })
        });

    let initials =
        score_initials(prepared_query, &title.initials, 0).max(if title.han_initials_start > 0 {
            score_initials(prepared_query, &title.initials, title.han_initials_start)
        } else {
            None
        });

    full.into_iter().chain(initials).max()
}

fn score_full_prefix(
    query: &str,
    haystack: &str,
    start_offset: usize,
    multi_han: bool,
) -> Option<i64> {
    let slice = &haystack[start_offset..];
    if !matches_pinyin_prefix(slice, query) {
        return None;
    }

    if start_offset == 0 && slice.len() == query.len() {
        return Some(if multi_han {
            FULL_EXACT_SCORE
        } else {
            SINGLE_HAN_EXACT_SCORE
        });
    }

    let extra = (haystack.len() as i64 - query.len() as i64).max(0);
    if query.len() < 3 {
        Some((SHORT_FULL_PREFIX_BASE - extra).max(INITIALS_PREFIX_FLOOR))
    } else {
        Some((FULL_PREFIX_BASE - extra).max(FULL_PREFIX_FLOOR))
    }
}

fn score_initials(query: &str, haystack: &str, start_offset: usize) -> Option<i64> {
    let slice = &haystack[start_offset..];
    if !slice.starts_with(query) {
        return None;
    }

    if start_offset == 0 && slice.len() == query.len() {
        return Some(INITIALS_EXACT_SCORE);
    }

    let extra = (haystack.len() as i64 - query.len() as i64).max(0);
    Some((INITIALS_PREFIX_BASE - extra).max(INITIALS_PREFIX_FLOOR))
}

/// ASCII prefix check that also lets `u` match the `v` folded from `lü`/`nü`
/// (`lvyou` and `luyou` both match `旅游`).
fn matches_pinyin_prefix(haystack: &str, query: &str) -> bool {
    if haystack.starts_with(query) {
        return true;
    }
    if query.len() > haystack.len() || !haystack.contains('v') {
        return false;
    }

    let hb = haystack.as_bytes();
    let qb = query.as_bytes();
    for i in 0..qb.len() {
        if hb[i] == qb[i] {
            continue;
        }
        if hb[i] == b'v' && qb[i] == b'u' && i > 0 && matches!(hb[i - 1], b'l' | b'n') {
            continue;
        }
        return false;
    }
    true
}

/// Phrases whose default single-character reading in the `pinyin` crate is
/// wrong, mapped to the ASCII full pinyin and initials they should produce.
/// Checked longest-listed first at the current position before falling back to
/// the single character.
const POLYPHONE_OVERRIDES: &[(&str, &str, &str)] = &[
    ("重新开始", "chongxinkaishi", "cxks"),
    ("重新開始", "chongxinkaishi", "cxks"),
    ("长截图", "changjietu", "cjt"),
    ("重庆", "chongqing", "cq"),
    ("重慶", "chongqing", "cq"),
    ("重新", "chongxin", "cx"),
    ("重复", "chongfu", "cf"),
    ("重启", "chongqi", "cq"),
    ("重装", "chongzhuang", "cz"),
    ("重置", "chongzhi", "cz"),
    ("长沙", "changsha", "cs"),
    ("長沙", "changsha", "cs"),
    ("长春", "changchun", "cc"),
    ("長春", "changchun", "cc"),
    ("长城", "changcheng", "cc"),
    ("長城", "changcheng", "cc"),
    ("长度", "changdu", "cd"),
    ("长安", "changan", "ca"),
    ("银行", "yinhang", "yh"),
    ("銀行", "yinhang", "yh"),
    ("行业", "hangye", "hy"),
    ("行情", "hangqing", "hq"),
    ("行列", "hanglie", "hl"),
    ("厦门", "xiamen", "xm"),
    ("音乐", "yinyue", "yy"),
    ("音樂", "yinyue", "yy"),
    ("乐器", "yueqi", "yq"),
    ("樂器", "yueqi", "yq"),
    ("睡觉", "shuijiao", "sj"),
    ("角色", "juese", "js"),
    ("空调", "kongtiao", "kt"),
    ("调整", "tiaozheng", "tz"),
    ("調整", "tiaozheng", "tz"),
    ("调试", "tiaoshi", "ts"),
    ("調試", "tiaoshi", "ts"),
    ("调色", "tiaose", "ts"),
    ("成都", "chengdu", "cd"),
    ("都市", "dushi", "ds"),
    ("首都", "shoudu", "sd"),
    ("西藏", "xizang", "xz"),
    ("藏族", "zangzu", "zz"),
    ("会计", "kuaiji", "kj"),
    ("會計", "kuaiji", "kj"),
    ("便宜", "pianyi", "py"),
    ("归还", "guihuan", "gh"),
    ("人参", "renshen", "rs"),
    ("参差", "cenci", "cc"),
    ("传记", "zhuanji", "zj"),
    ("校对", "jiaodui", "jd"),
    ("校正", "jiaozheng", "jz"),
    ("模样", "muyang", "my"),
    ("埋怨", "manyuan", "my"),
    ("秘鲁", "bilu", "bl"),
    ("给予", "jiyu", "jy"),
    ("出差", "chuchai", "cc"),
    ("游说", "youshui", "ys"),
    ("类似", "leisi", "ls"),
    ("相似", "xiangsi", "xs"),
    ("星宿", "xingxiu", "xx"),
    ("提防", "difang", "df"),
    ("恐吓", "konghe", "kh"),
    ("堵塞", "duse", "ds"),
    ("弹窗", "tanchuang", "tc"),
    ("弹出", "tanchu", "tc"),
    ("着火", "zhaohuo", "zh"),
    ("着急", "zhaoji", "zj"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fuzzy_score;

    #[test]
    fn builds_full_pinyin_and_initials() {
        let pinyin = PinyinTitle::from_text("微信读书").unwrap();
        assert_eq!(pinyin.full(), "weixindushu");
        assert_eq!(pinyin.initials(), "wxds");
    }

    #[test]
    fn non_han_titles_have_no_pinyin() {
        assert!(PinyinTitle::from_text("safari").is_none());
        assert!(PinyinTitle::from_text("visual studio code").is_none());
        assert!(PinyinTitle::from_text("12345").is_none());
        assert!(PinyinTitle::from_text("").is_none());
    }

    #[test]
    fn latin_letters_in_a_han_title_keep_their_place() {
        let pinyin = PinyinTitle::from_text("微信wechat").unwrap();
        assert_eq!(pinyin.full(), "weixinwechat");
        assert_eq!(pinyin.initials(), "wxwechat");
    }

    #[test]
    fn numeric_and_latin_prefixes_still_match_their_han_portion() {
        let report = PinyinTitle::from_text("2026年报.pdf").unwrap();
        assert!(pinyin_title_score("nianbao", &report).is_some());
        assert!(pinyin_title_score("nb", &report).is_some());

        let qq_music = PinyinTitle::from_text("qq音乐").unwrap();
        assert!(pinyin_title_score("qqyinyue", &qq_music).is_some());
        assert!(pinyin_title_score("qqyy", &qq_music).is_some());
        assert!(pinyin_title_score("yinyue", &qq_music).is_some());
        assert!(pinyin_title_score("yy", &qq_music).is_some());

        // A Han-leading title still outranks a prefixed title for the same Han query.
        let music = PinyinTitle::from_text("音乐").unwrap();
        assert!(
            pinyin_title_score("yinyue", &music).unwrap()
                > pinyin_title_score("yinyue", &qq_music).unwrap()
        );
    }

    #[test]
    fn file_extensions_do_not_bleed_into_pinyin_matches() {
        let pdf = PinyinTitle::from_text("微信.pdf").unwrap();
        assert_eq!(pdf.full(), "weixin.pdf");
        assert_eq!(pdf.initials(), "wx.pdf");
        assert!(pinyin_title_score("weixin", &pdf).is_some());
        assert!(pinyin_title_score("wx", &pdf).is_some());
        assert_eq!(pinyin_title_score("weixinp", &pdf), None);
        assert_eq!(pinyin_title_score("wxp", &pdf), None);

        let md = PinyinTitle::from_text("报告.md").unwrap();
        assert_eq!(pinyin_title_score("baogaom", &md), None);

        // Dots between Han characters still merge normally.
        let dotted = PinyinTitle::from_text("微信.读书").unwrap();
        assert_eq!(dotted.full(), "weixindushu");
        assert_eq!(dotted.initials(), "wxds");
    }

    #[test]
    fn mid_title_syllable_boundaries_match_three_plus_letter_full_pinyin() {
        let wecom = PinyinTitle::from_text("企业微信").unwrap();
        let netease = PinyinTitle::from_text("网易云音乐").unwrap();
        let pan = PinyinTitle::from_text("百度网盘").unwrap();
        let travel = PinyinTitle::from_text("国际旅游").unwrap();

        assert!(pinyin_title_score("weixin", &wecom).is_some());
        assert!(pinyin_title_score("yinyue", &netease).is_some());
        assert!(pinyin_title_score("wangpan", &pan).is_some());
        assert!(pinyin_title_score("lvyou", &travel).is_some());
        assert!(pinyin_title_score("luyou", &travel).is_some());

        // Two-letter queries do not match mid-title syllables or initials.
        assert_eq!(pinyin_title_score("wx", &wecom), None);
        assert_eq!(pinyin_title_score("yy", &netease), None);

        // Exact and prefix matches still outrank mid-title matches.
        let weixin = PinyinTitle::from_text("微信").unwrap();
        let weread = PinyinTitle::from_text("微信读书").unwrap();
        let s_exact = pinyin_title_score("weixin", &weixin).unwrap();
        let s_prefix = pinyin_title_score("weixin", &weread).unwrap();
        let s_mid = pinyin_title_score("weixin", &wecom).unwrap();
        assert!(s_exact > s_prefix && s_prefix > s_mid);
    }

    #[test]
    fn u_umlaut_syllables_match_both_v_and_u() {
        let travel = PinyinTitle::from_text("旅游").unwrap();
        assert_eq!(travel.full(), "lvyou");
        assert!(travel.full().is_ascii());
        assert_eq!(pinyin_title_score("lvyou", &travel), Some(FULL_EXACT_SCORE));
        assert_eq!(pinyin_title_score("luyou", &travel), Some(FULL_EXACT_SCORE));
        assert!(pinyin_title_score("lv", &travel).is_some());
        assert!(pinyin_title_score("lu", &travel).is_some());
        assert!(pinyin_title_score("ly", &travel).is_some());

        let strategy = PinyinTitle::from_text("策略").unwrap();
        assert_eq!(strategy.full(), "celve");
        assert_eq!(
            pinyin_title_score("celve", &strategy),
            Some(FULL_EXACT_SCORE)
        );
        assert_eq!(
            pinyin_title_score("celue", &strategy),
            Some(FULL_EXACT_SCORE)
        );

        let girl = PinyinTitle::from_text("女生").unwrap();
        assert_eq!(girl.full(), "nvsheng");
        assert_eq!(pinyin_title_score("nvsheng", &girl), Some(FULL_EXACT_SCORE));
        assert_eq!(pinyin_title_score("nusheng", &girl), Some(FULL_EXACT_SCORE));
    }

    #[test]
    fn punctuation_and_spaces_do_not_split_syllables() {
        let pinyin = PinyinTitle::from_text("微信 - 读书").unwrap();
        assert_eq!(pinyin.full(), "weixindushu");
        assert_eq!(pinyin.initials(), "wxds");
    }

    #[test]
    fn polyphone_overrides_pick_the_reading_the_word_needs() {
        assert_eq!(
            PinyinTitle::from_text("重庆银行").unwrap().full(),
            "chongqingyinhang"
        );
        assert_eq!(
            PinyinTitle::from_text("重庆银行").unwrap().initials(),
            "cqyh"
        );
        assert_eq!(PinyinTitle::from_text("长沙").unwrap().full(), "changsha");
        assert_eq!(PinyinTitle::from_text("音乐").unwrap().full(), "yinyue");
        assert_eq!(
            PinyinTitle::from_text("重新开始").unwrap().full(),
            "chongxinkaishi"
        );
        assert_eq!(
            PinyinTitle::from_text("重新开始").unwrap().initials(),
            "cxks"
        );
        assert_eq!(PinyinTitle::from_text("弹窗").unwrap().full(), "tanchuang");
        assert_eq!(PinyinTitle::from_text("类似").unwrap().full(), "leisi");
    }

    #[test]
    fn polyphone_overrides_are_all_ascii_non_redundant_and_prefix_safe() {
        for (idx, &(phrase, full, initials)) in POLYPHONE_OVERRIDES.iter().enumerate() {
            assert!(full.is_ascii(), "{phrase}: non-ASCII full {full}");
            assert!(
                initials.is_ascii(),
                "{phrase}: non-ASCII initials {initials}"
            );

            // Every override must actually differ from the single-character default.
            let mut default_full = String::new();
            let mut default_initials = String::new();
            for ch in phrase.chars() {
                let p = ch.to_pinyin().expect("override phrase must be Han");
                push_normalized_pinyin(&mut default_full, p.plain());
                push_normalized_pinyin(&mut default_initials, p.first_letter());
            }
            assert!(
                default_full != full || default_initials != initials,
                "{phrase} matches default reading ({default_full}/{default_initials})"
            );

            // No earlier entry may shadow a longer later entry with the same prefix.
            for &(earlier, _, _) in &POLYPHONE_OVERRIDES[..idx] {
                assert!(
                    !phrase.starts_with(earlier),
                    "{phrase} is shadowed by earlier override {earlier}"
                );
            }
        }
    }

    #[test]
    fn long_han_titles_never_produce_negative_scores() {
        let long_title = "微信".repeat(200);
        let pinyin = PinyinTitle::from_text(&long_title).unwrap();
        assert!(pinyin_title_score("wei", &pinyin).unwrap() > 0);
        assert!(pinyin_title_score("wx", &pinyin).unwrap() > 0);
    }

    #[test]
    fn prepare_accepts_syllable_separators() {
        assert_eq!(prepare_pinyin_query("weixin").as_deref(), Some("weixin"));
        assert_eq!(prepare_pinyin_query("wei xin").as_deref(), Some("weixin"));
        assert_eq!(prepare_pinyin_query("wei'xin").as_deref(), Some("weixin"));
        assert_eq!(prepare_pinyin_query("Wei-Xin").as_deref(), Some("weixin"));
    }

    #[test]
    fn prepare_rejects_non_letter_and_too_short_queries() {
        assert_eq!(prepare_pinyin_query("w"), None);
        assert_eq!(prepare_pinyin_query("wx1"), None);
        assert_eq!(prepare_pinyin_query("微信"), None);
        assert_eq!(prepare_pinyin_query("weixin/"), None);
        assert_eq!(prepare_pinyin_query(""), None);
        assert_eq!(prepare_pinyin_query("--help"), None);
        assert_eq!(prepare_pinyin_query("-wx"), None);
        assert_eq!(prepare_pinyin_query("wx-"), None);
        assert_eq!(prepare_pinyin_query("'wx'"), None);
    }

    #[test]
    fn full_pinyin_and_initials_match() {
        let pinyin = PinyinTitle::from_text("微信").unwrap();
        assert_eq!(pinyin_title_score("", &pinyin), None);
        assert!(pinyin_title_score("weixin", &pinyin).is_some());
        assert!(pinyin_title_score("wei", &pinyin).is_some());
        assert!(pinyin_title_score("wx", &pinyin).is_some());
        assert_eq!(pinyin_title_score("qq", &pinyin), None);
    }

    #[test]
    fn initials_match_skip_across_syllables() {
        let pinyin = PinyinTitle::from_text("微信读书").unwrap();
        assert!(pinyin_title_score("wxd", &pinyin).is_some());
        assert!(pinyin_title_score("wxds", &pinyin).is_some());
    }

    #[test]
    fn single_han_exact_stays_below_multi_han_exact() {
        let tea = PinyinTitle::from_text("茶").unwrap();
        let weixin = PinyinTitle::from_text("微信").unwrap();
        let music = PinyinTitle::from_text("音乐").unwrap();

        assert_eq!(
            pinyin_title_score("cha", &tea),
            Some(SINGLE_HAN_EXACT_SCORE)
        );
        assert!(!tea.is_multi_han_exact_full("cha"));
        assert!(weixin.is_multi_han_exact_full("weixin"));
        // Polyphone 2-char override still counts as 2 Han chars.
        assert!(music.is_multi_han_exact_full("yinyue"));
        assert!(
            pinyin_title_score("weixin", &weixin).unwrap()
                > pinyin_title_score("cha", &tea).unwrap()
        );
    }

    #[test]
    fn pinyin_scores_below_the_same_match_on_the_title_itself() {
        let pinyin = PinyinTitle::from_text("微信").unwrap();
        let exact = pinyin_title_score("weixin", &pinyin).unwrap();
        let latin_exact = fuzzy_score("weixin", "weixin").unwrap();
        assert!(exact < latin_exact, "pinyin {exact} < latin {latin_exact}");

        let initials = pinyin_title_score("wx", &pinyin).unwrap();
        assert!(initials < exact, "initials {initials} < full {exact}");
    }
}
