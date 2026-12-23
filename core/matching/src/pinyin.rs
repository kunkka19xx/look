//! Pinyin search for titles written in Chinese.
//!
//! Typing `weixin` or `wx` should find the title `微信` the same way `vsc`
//! finds `Visual Studio Code`. The conversion runs once per title when the
//! engine loads its candidates, never in the per-keystroke query loop.
//!
//! Full pinyin is concatenated without separators (`weixindushu`) so a query
//! typed as one word — the way pinyin input methods turn it into characters —
//! lines up with it. Initials keep one letter per syllable (`wxd s` → `wxds`).
//! Non-Han Latin letters in the title keep their place in both haystacks, so
//! `微信 WeChat` still matches `wxwechat`.
//!
//! The `pinyin` crate converts one character at a time from a single default
//! reading, which is wrong for a handful of very common words (`重庆` would be
//! `zhongqing`, `长沙` `zhangsha`, `音乐` `yinle`). [`POLYPHONE_OVERRIDES`]
//! corrects the ones that show up in app names, documents and folders.

use pinyin::ToPinyin;

/// How much of the title `fuzzy_score` does a pinyin match keep. A real
/// `Weixin` title still beats `微信` for the query `weixin` (2000 vs 1880), but
/// pinyin stays well above unrelated fuzzy subsequences.
const FULL_PINYIN_PERCENT: i64 = 94;
/// Initials are a weaker signal than a full spelling (`wx` matches many
/// titles), so they carry a larger discount.
const INITIALS_PERCENT: i64 = 75;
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
}

impl PinyinTitle {
    /// Build pinyin haystacks for `text`, or `None` when `text` contains no
    /// character with a pinyin reading.
    ///
    /// `text` is expected to be search-normalized (lowercase). ASCII letters
    /// and digits are carried through verbatim; punctuation and whitespace are
    /// dropped so they can never split a syllable.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut full = String::with_capacity(text.len() * 2);
        let mut initials = String::with_capacity(text.len());
        let mut has_han = false;
        let mut i = 0;

        while i < text.len() {
            let rest = &text[i..];

            if let Some((phrase, phrase_full, phrase_initials)) = POLYPHONE_OVERRIDES
                .iter()
                .find(|(phrase, _, _)| rest.starts_with(phrase))
            {
                full.push_str(phrase_full);
                initials.push_str(phrase_initials);
                has_han = true;
                i += phrase.len();
                continue;
            }

            let ch = rest.chars().next().unwrap();
            i += ch.len_utf8();

            if let Some(pinyin) = ch.to_pinyin() {
                has_han = true;
                full.push_str(pinyin.plain());
                initials.push_str(pinyin.first_letter());
            } else if ch.is_ascii_alphanumeric() {
                let lower = ch.to_ascii_lowercase();
                full.push(lower);
                initials.push(lower);
            }
        }

        has_han.then_some(Self { full, initials })
    }

    /// Concatenated full pinyin, e.g. `weixindushu`.
    pub fn full(&self) -> &str {
        &self.full
    }

    /// First letter of each syllable, e.g. `wxds`.
    pub fn initials(&self) -> &str {
        &self.initials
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
    let mut out = String::with_capacity(query.len());

    for ch in query.chars() {
        if ch.is_ascii_alphabetic() {
            out.push(ch.to_ascii_lowercase());
        } else if ch.is_whitespace() || matches!(ch, '\'' | '’' | '-') {
            continue;
        } else {
            return None;
        }
    }

    (out.len() >= MIN_QUERY_CHARS).then_some(out)
}

/// Best score for a prepared pinyin query against a title's pinyin haystacks.
///
/// Only a prefix match counts: pinyin is typed from the start of a title
/// (`wei`, `weixin`, `wx`, `wxd`), so the bounded DP the Latin path runs for
/// mid-string subsequences buys nothing here and would cost a DP pass per Han
/// candidate on every keystroke. A byte comparison keeps the hot loop cheap.
pub fn pinyin_title_score(prepared_query: &str, title: &PinyinTitle) -> Option<i64> {
    let full =
        prefix_score(prepared_query, &title.full).map(|score| score * FULL_PINYIN_PERCENT / 100);
    let initials =
        prefix_score(prepared_query, &title.initials).map(|score| score * INITIALS_PERCENT / 100);
    full.into_iter().chain(initials).max()
}

/// Same scale `fuzzy_score` uses for the Latin path's exact and prefix matches,
/// so pinyin scores compare directly with them.
fn prefix_score(query: &str, haystack: &str) -> Option<i64> {
    if haystack == query {
        Some(2_000)
    } else if haystack.starts_with(query) {
        Some(1_500 - (haystack.len() as i64 - query.len() as i64).max(0))
    } else {
        None
    }
}

/// Phrases whose default single-character reading is wrong, mapped to the
/// full pinyin and initials they should produce. Checked longest-listed first
/// at the current position before falling back to the single character.
const POLYPHONE_OVERRIDES: &[(&str, &str, &str)] = &[
    ("重新开始", "chongxinkaishi", "cxks"),
    ("重庆", "chongqing", "cq"),
    ("重新", "chongxin", "cx"),
    ("重复", "chongfu", "cf"),
    ("重启", "chongqi", "cq"),
    ("重装", "chongzhuang", "cz"),
    ("重置", "chongzhi", "cz"),
    ("长沙", "changsha", "cs"),
    ("长春", "changchun", "cc"),
    ("长城", "changcheng", "cc"),
    ("成长", "chengzhang", "cz"),
    ("校长", "xiaozhang", "xz"),
    ("家长", "jiazhang", "jz"),
    ("局长", "juzhang", "jz"),
    ("部长", "buzhang", "bz"),
    ("银行", "yinhang", "yh"),
    ("行业", "hangye", "hy"),
    ("行情", "hangqing", "hq"),
    ("行列", "hanglie", "hl"),
    ("厦门", "xiamen", "xm"),
    ("大厦", "dasha", "ds"),
    ("音乐", "yinyue", "yy"),
    ("乐器", "yueqi", "yq"),
    ("乐园", "leyuan", "ly"),
    ("睡觉", "shuijiao", "sj"),
    ("角色", "juese", "js"),
    ("空调", "kongtiao", "kt"),
    ("调整", "tiaozheng", "tz"),
    ("调查", "diaocha", "dc"),
    ("调试", "tiaoshi", "ts"),
    ("成都", "chengdu", "cd"),
    ("都市", "dushi", "ds"),
    ("首都", "shoudu", "sd"),
    ("西藏", "xizang", "xz"),
    ("藏族", "zangzu", "zz"),
    ("会计", "kuaiji", "kj"),
    ("朝阳", "chaoyang", "cy"),
    ("便宜", "pianyi", "py"),
    ("归还", "guihuan", "gh"),
    ("人参", "renshen", "rs"),
    ("参差", "cenci", "cc"),
    ("传记", "zhuanji", "zj"),
    ("校对", "jiaodui", "jd"),
    ("校正", "jiaozheng", "jz"),
    ("学校", "xuexiao", "xx"),
    ("校园", "xiaoyuan", "xy"),
    ("校友", "xiaoyou", "xy"),
    ("校服", "xiaofu", "xf"),
    ("模样", "muyang", "my"),
    ("埋怨", "manyuan", "my"),
    ("秘鲁", "bilu", "bl"),
    ("给予", "jiyu", "jy"),
    ("出差", "chuchai", "cc"),
    ("游说", "youshui", "ys"),
    ("似的", "shide", "sd"),
    ("星宿", "xingxiu", "xx"),
    ("提防", "difang", "df"),
    ("恐吓", "konghe", "kh"),
    ("堵塞", "duse", "ds"),
    ("折腾", "zheteng", "zt"),
    ("打折", "dazhe", "dz"),
    ("油炸", "youzha", "yz"),
    ("弹幕", "danmu", "dm"),
    ("子弹", "zidan", "zd"),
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
    }

    #[test]
    fn full_pinyin_and_initials_match() {
        let pinyin = PinyinTitle::from_text("微信").unwrap();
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
    fn pinyin_scores_below_the_same_match_on_the_title_itself() {
        let pinyin = PinyinTitle::from_text("微信").unwrap();
        let exact = pinyin_title_score("weixin", &pinyin).unwrap();
        let latin_exact = fuzzy_score("weixin", "weixin").unwrap();
        assert!(exact < latin_exact, "pinyin {exact} < latin {latin_exact}");

        let initials = pinyin_title_score("wx", &pinyin).unwrap();
        assert!(initials < exact, "initials {initials} < full {exact}");
    }
}
