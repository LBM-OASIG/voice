/// Chinese numeral → Arabic digit conversion module.
///
/// Three-layer pipeline (to be implemented in Tasks 2-4):
///   Layer 1: Sentence segmentation — scan text for Chinese numeral segments
///   Layer 2: Classification — route segment to appropriate parser
///   Layer 3: Output reconstruction — replace converted segments in original text
use chinese_number::{ChineseCountMethod, ChineseToNumber};

/// Digit mapping: Chinese numeral character → Arabic digit character.
pub(crate) const DIGIT_MAP: &[(char, char)] = &[
    ('零', '0'),
    ('〇', '0'),
    ('一', '1'),
    ('二', '2'),
    ('三', '3'),
    ('四', '4'),
    ('五', '5'),
    ('六', '6'),
    ('七', '7'),
    ('八', '8'),
    ('九', '9'),
];

/// All Chinese numeral-related characters for segment detection.
pub(crate) const CHINESE_NUMERALS: &[char] = &[
    '零', '〇', '一', '二', '三', '四', '五', '六', '七', '八', '九', '十', '百', '千', '万', '亿',
    '两', '点', '分', '之',
];

/// Context anchors: when a numeral segment is followed by one of these,
/// use per-character (逐字) mode instead of composite parsing.
pub(crate) const CONTEXT_ANCHORS: &[&str] = &[
    "年", "月", "日", "号", "楼", "层", "室", "房", "栋", "单元", "门",
];

/// Idiom protection list — these phrases pass through unmodified.
/// Sorted by length descending so longest match is checked first.
pub(crate) const IDIOM_PROTECTION: &[&str] = &[
    "一心一意",
    "七上八下",
    "不三不四",
    "三心二意",
    "四面八方",
    "五颜六色",
    "九牛一毛",
    "十全十美",
    "半斤八两",
    "万无一失",
    "乱七八糟",
    "举一反三",
    "一般",
];

/// Check if a character is CJK context — either a CJK Unified Ideograph
/// (U+4E00–U+9FFF), CJK Symbols/Punctuation (U+3000–U+303F), or
/// Fullwidth Form (U+FF00–U+FFEF). Used by the idiom heuristic to detect
/// when a single-digit segment is embedded in Chinese text vs mixed content.
fn is_cjk_context(c: char) -> bool {
    let code = c as u32;
    (0x4E00..=0x9FFF).contains(&code)       // CJK Unified Ideographs
        || (0x3000..=0x303F).contains(&code) // CJK Symbols & Punctuation
        || (0xFF00..=0xFFEF).contains(&code) // Fullwidth Forms
}

/// Check if a Chinese unit character (十百千万亿).
fn is_unit_char(c: char) -> bool {
    matches!(c, '十' | '百' | '千' | '万' | '亿')
}

/// Safely parse minute values for time expressions, avoiding crate panics.
///
/// chinese-number 0.7.8 panics on certain inputs (e.g. "零五"),
/// so we try naive-first then fall back to full ChineseToNumber.
fn parse_minutes_safe(s: &str) -> String {
    // Try naive first (handles "零五"→5 safely, avoids ChineseToNumber panic)
    if let Ok(val) = <&str as ChineseToNumber<i64>>::to_number_naive(&s) {
        return val.to_string();
    }
    // Then try full ChineseToNumber (handles "十二"→12, "一十二"→12)
    // Guard against zero-prefixed panics (already handled by naive above,
    // but defensive check for edge cases like "零" being treated as single-char)
    let is_zero_prefix = s.starts_with('零') || s.starts_with('〇');
    if !is_zero_prefix || s.chars().count() == 1 {
        if let Ok(val) =
            <&str as ChineseToNumber<i64>>::to_number(&s, ChineseCountMethod::TenThousand)
        {
            return val.to_string();
        }
    }
    // Last resort: DIGIT_MAP per-char + unit mapping (十→10, etc.)
    let mut out = String::new();
    for ch in s.chars() {
        if let Some(&(_, ar)) = DIGIT_MAP.iter().find(|&&(cn, _)| cn == ch) {
            out.push(ar);
        } else {
            match ch {
                '十' => out.push_str("10"),
                '百' => out.push_str("100"),
                _ => out.push(ch),
            }
        }
    }
    out
}

/// Determine whether the fractional part after `点` should be treated as
/// a time expression (HH:MM) rather than a decimal.
///
/// Three rules (matching 豆包 input method behavior):
/// 1. Parses as a valid compound Chinese number < 60 → time
///    e.g., "十二" → 12 → time, "三十四" → 34 → time
/// 2. Starts with 零/〇 and is exactly 2 characters → zero-padded minutes
///    e.g., "零二" → "02" → time
/// 3. Ends with 分 → time expression (minute part checked by caller)
///    e.g., "十分" → 10 → time
///
/// Single-character fractions are never time:
///   "零点五" = 0.5 (decimal), not 00:05
///   "三点一" = 3.1 (decimal), not 3:01
fn is_time_expression(frac: &str) -> bool {
    // Single 十 after 点 = 10 minutes (always time, never a decimal digit)
    if frac == "十" {
        return true;
    }

    // Single-char after 点 is always a decimal digit, never time
    if frac.chars().count() == 1 {
        return false;
    }

    // Rule 3 (checked first): ends with 分 → time expression
    if frac.ends_with('分') {
        return true;
    }

    // Rule 1: Valid compound number < 60.
    // Skip if starts with 零/〇 — chinese-number 0.7.8 panics on
    // zero-prefixed multi-char inputs (internal assertion failure).
    let is_zero_prefixed = frac.starts_with('零') || frac.starts_with('〇');
    if !is_zero_prefixed {
        if let Ok(val) =
            <&str as ChineseToNumber<i64>>::to_number(&frac, ChineseCountMethod::TenThousand)
        {
            if (0..60).contains(&val) {
                return true;
            }
        }
    }

    // Rule 2: 零/〇 prefix + exactly 2 chars → zero-padded minutes.
    // This is safe: no ChineseToNumber call required.
    let chars: Vec<char> = frac.chars().collect();
    if chars.len() == 2 && is_zero_prefixed && DIGIT_MAP.iter().any(|&(cn, _)| cn == chars[1]) {
        return true;
    }

    false
}

/// Convert Chinese numerals in `text` to Arabic digits.
///
/// Pipeline:
/// 1. Collect consecutive CHINESE_NUMERALS chars into segments
/// 2. Process each segment via `process_segment`
/// 3. Non-numeral / idiom-protected text passes through verbatim
pub fn chinese_to_arabic(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut byte_pos = 0;

    while byte_pos < text.len() {
        let remaining = &text[byte_pos..];

        // 1. Idiom protection — check before any numeral processing
        let mut idiom_matched = false;
        for idiom in IDIOM_PROTECTION {
            if remaining.starts_with(idiom) {
                result.push_str(idiom);
                byte_pos += idiom.len();
                idiom_matched = true;
                break;
            }
        }
        if idiom_matched {
            continue;
        }

        let ch = remaining.chars().next().unwrap();
        let ch_len = ch.len_utf8();

        // 2. Special case: 零下 prefix → negative number
        if remaining.starts_with("零下") {
            let after = &remaining["零下".len()..];
            if after.is_empty() || !after.starts_with(|c: char| CHINESE_NUMERALS.contains(&c)) {
                // "零下" with no following numerals — treat as normal text
                result.push_str("零下");
                byte_pos += "零下".len();
                continue;
            }
            // Skip past "零下" and collect consecutive numeral chars
            let neg_start = byte_pos + "零下".len();
            let mut neg_end = neg_start;
            while neg_end < text.len() {
                let next = text[neg_end..].chars().next().unwrap();
                if !CHINESE_NUMERALS.contains(&next) {
                    break;
                }
                neg_end += next.len_utf8();
            }
            let segment = &text[neg_start..neg_end];
            let (has_anchor, anchor_len) = find_anchor(text, neg_end);
            result.push_str(&format!("-{}", process_segment(segment)));
            if has_anchor {
                result.push_str(&text[neg_end..neg_end + anchor_len]);
                byte_pos = neg_end + anchor_len;
            } else {
                byte_pos = neg_end;
            }
            continue;
        }

        // 3. Check if this char starts a numeral segment
        if CHINESE_NUMERALS.contains(&ch) {
            // Collect consecutive numeral chars into a segment
            let segment_start = byte_pos;
            let mut segment_end = byte_pos + ch_len;

            while segment_end < text.len() {
                let next = text[segment_end..].chars().next().unwrap();
                if !CHINESE_NUMERALS.contains(&next) {
                    break;
                }
                // Special case: "零下" + numeral is a negative number pattern.
                // Don't let "零" get absorbed into the preceding segment —
                // the main loop's "零下" special case will handle it.
                if next == '零'
                    && text[segment_end..].starts_with("零下")
                    && text[segment_end..]["零下".len()..]
                        .chars()
                        .next()
                        .map_or(false, |c| CHINESE_NUMERALS.contains(&c))
                {
                    break;
                }
                segment_end += next.len_utf8();
            }

            let segment = &text[segment_start..segment_end];

            // 3. Check for context anchor after the segment.
            let (has_anchor, anchor_len) = find_anchor(text, segment_end);

            // 4. Idiom heuristic: single-char segments embedded in CJK text
            //    (next OR prev char is also CJK, no anchor) are almost always
            //    part of a Chinese idiom/compound (四仰八叉, 三心二意...).
            //    Skip conversion to avoid false positives.
            if segment.chars().count() == 1 && !has_anchor {
                let next = text[segment_end..].chars().next();
                let next_is_cjk = next.map_or(false, is_cjk_context);
                let prev_is_cjk = result.chars().last().map_or(false, is_cjk_context);
                // Round — Cjk → End of text without preceding numeral
                let round = next.is_none() && prev_is_cjk;
                if next_is_cjk || round {
                    result.push_str(segment);
                    byte_pos = segment_end;
                    continue;
                }
            }

            let seg_result = process_segment(segment);
            result.push_str(&seg_result);

            // 5. 时/十 ASR 同音补偿: 如果数字段以 X点Y(Y单字符)结尾,
            //    且下一个字符是"时"(ASR把"十"听成"时"),尝试把"时"当作"十"
            //    重新解析整个段,若能得到时间格式(含":")则使用修正结果.
            //    例: "九点一时"→把"时"当"十"→"九点一十"→"9:10"
            let next_char = text[segment_end..].chars().next();
            if next_char == Some('时') && !has_anchor {
                if let Some(dot_pos) = segment.find('点') {
                    let after_dot = &segment[dot_pos + "点".len()..];
                    if after_dot.chars().count() == 1 {
                        let merged = format!("{}{}", segment, '十');
                        let merged_result = process_segment(&merged);
                        if merged_result.contains(':') {
                            // 替换刚push的段输出为修正结果,跳过"时"
                            let current_len = result.len();
                            result.truncate(current_len - seg_result.len());
                            result.push_str(&merged_result);
                            byte_pos = segment_end + '时'.len_utf8();
                            continue;
                        }
                    }
                }
            }

            if has_anchor {
                result.push_str(&text[segment_end..segment_end + anchor_len]);
                byte_pos = segment_end + anchor_len;
            } else {
                byte_pos = segment_end;
            }
        } else {
            result.push(ch);
            byte_pos += ch_len;
        }
    }

    result
}

/// Apply `chinese_to_arabic` conversion to `text` and print it.
///
/// Handles BPE space merging: SentencePiece inserts spaces between Chinese
/// tokens (e.g. `二 〇 二 六 年`), so spaces are stripped before conversion.
/// This is the unified output function for all ASR transcription paths.
/// Format transcription text: normalize BPE, dedup punctuation, convert numerals.
/// Separated from print_transcription for testability.
pub(crate) fn format_transcription<'a>(text: &'a str) -> String {
    let normalized = crate::recording::normalize_bpe_text(text);
    let deduped = crate::recording::deduplicate_punctuation(&normalized);
    chinese_to_arabic(&deduped)
}

pub fn print_transcription(text: &str) {
    println!("{}", format_transcription(text));
}

/// Check if a CONTEXT_ANCHOR starts at the given byte position.
/// Returns `(matched, byte_length)` — `(false, 0)` if no anchor matches.
fn find_anchor(text: &str, byte_pos: usize) -> (bool, usize) {
    let remaining = &text[byte_pos..];
    for &anchor in CONTEXT_ANCHORS {
        if remaining.starts_with(anchor) {
            return (true, anchor.len());
        }
    }
    (false, 0)
}

/// Process a collected numeral segment with pattern recognition.
///
/// Strategy (checked in order):
/// 1. `零下` prefix → negate the remainder
/// 2. `X分之Y` pattern → fraction (Y/X), or percentage/per mille for 百/千
/// 3. `X点Y` pattern → decimal (X.Y)
/// 4. Composite number parsing via `chinese-number` crate
/// 5. Naive digit-by-digit parsing
/// 6. Last resort: manual per-character DIGIT_MAP lookup
fn process_segment(segment: &str) -> String {
    // Pattern 1: 零下 → negative number (already stripped in main loop, but keep for safety)
    if let Some(rest) = segment.strip_prefix("零下") {
        return format!("-{}", parse_number_value(rest));
    }

    // Pattern 2: X分之Y → fraction (Y/X), 百分之X → X%, 千分之X → X‰
    // Use process_segment() recursively for suffix/prefix to handle nested patterns
    // (e.g. "百分之十点五" where suffix "十点五" is itself a decimal).
    if let Some(fen_idx) = segment.find("分之") {
        let prefix = &segment[..fen_idx];
        let suffix = &segment[fen_idx + "分之".len()..];
        return match prefix {
            "百" => format!("{}%", process_segment(suffix)),
            "千" => format!("{}‰", process_segment(suffix)),
            "万" => {
                let raw = process_segment(suffix);
                let val: f64 = raw.parse().unwrap_or(0.0);
                format!("{}%", val / 100.0)
            }
            _ => format!("{}/{}", process_segment(suffix), process_segment(prefix)),
        };
    }

    // Pattern 3: X点Y → decimal or time (HH:MM)
    if let Some(dot_idx) = segment.find("点") {
        let int_part = &segment[..dot_idx];
        let frac_part = &segment[dot_idx + "点".len()..];

        let int_str = if int_part.is_empty() || int_part == "零" || int_part == "〇" {
            "0".to_string()
        } else {
            parse_number_value(int_part)
        };

        // Check if this is a time expression (like 十二→12min, 零二→02min)
        if is_time_expression(frac_part) {
            let minute_part = if frac_part.ends_with('分') {
                &frac_part[..frac_part.len() - "分".len()]
            } else {
                frac_part
            };
            // Use safe minute parsing — chinese-number 0.7.8 panics on
            // zero-prefixed inputs like "零五", so try naive first.
            let min_str = parse_minutes_safe(minute_part);
            if let Ok(min_val) = min_str.parse::<i64>() {
                if (0..60).contains(&min_val) {
                    // When int_str has spaces (parse_number_value fell back to
                    // per-char greedy), try LTR on int_part to split out the
                    // hour from the preceding number. This handles cases like
                    // "一十二九点十二" → "一十二"+"九点十二" → "12 9:12"
                    // instead of greedy "1 10 2 9:12".
                    if int_str.contains(' ') {
                        let ltr_result = parse_left_to_right(int_part);
                        if !ltr_result.is_empty() {
                            let parts: Vec<&str> = ltr_result.split(' ').collect();
                            if parts.len() >= 2 {
                                if let Ok(hour_val) = parts[parts.len() - 1].parse::<i64>() {
                                    if (0..24).contains(&hour_val) {
                                        let num_part = parts[..parts.len() - 1].join(" ");
                                        let time_str =
                                            format!("{}:{:02}", hour_val, min_val.min(59));
                                        return if num_part.is_empty() {
                                            time_str
                                        } else {
                                            format!("{} {}", num_part, time_str)
                                        };
                                    }
                                }
                            }
                        }
                    }
                    return format!("{}:{:02}", int_str, min_val.min(59));
                }
            }
            // parse failure or val >= 60 — fall through to decimal/partial
        }

        // Check if fractional part is pure decimal digits (all in DIGIT_MAP)
        let all_digits: bool = frac_part
            .chars()
            .all(|c| DIGIT_MAP.iter().any(|&(cn, _)| cn == c));

        let frac_str: String = if all_digits {
            frac_part
                .chars()
                .map(|c| {
                    DIGIT_MAP
                        .iter()
                        .find(|&&(cn, _)| cn == c)
                        .map(|&(_, ar)| ar)
                        .unwrap_or(c)
                })
                .collect()
        } else {
            // Mixed content: keep 点, convert only DIGIT_MAP chars
            return format!(
                "{}点{}",
                int_str,
                frac_part
                    .chars()
                    .map(|c| {
                        DIGIT_MAP
                            .iter()
                            .find(|&&(cn, _)| cn == c)
                            .map(|&(_, ar)| ar)
                            .unwrap_or(c)
                    })
                    .collect::<String>()
            );
        };

        return format!("{}.{}", int_str, frac_str);
    }

    // Fall through to general parsing
    parse_number_value(segment)
}

/// Parse a pure Chinese number segment into its Arabic digit string.
///
/// Tries (in order):
/// 1. Standalone units: 百→100, 千→1000, 万→10000, 亿→100000000
/// 2. Composite number parsing via chinese-number crate's `to_number()`
/// 3. If segment contains unit characters (十百千万亿) and composite fails:
///    greedy longest-match per position with space separation
/// 4. Naive digit-by-digit via `to_number_naive()`
/// 5. Manual per-character DIGIT_MAP lookup
fn parse_number_value(segment: &str) -> String {
    // Handle standalone units: 百→100, 千→1000, 万→10000, 亿→100000000
    match segment {
        "百" => return "100".to_string(),
        "千" => return "1000".to_string(),
        "万" => return "10000".to_string(),
        "亿" => return "100000000".to_string(),
        _ => {}
    }

    // Count unit chars to decide parsing strategy.
    let unit_count = segment.chars().filter(|&c| is_unit_char(c)).count();

    // If there are 2+ unit chars, try left-to-right longest match FIRST.
    // This prevents chinese-number crate from over-consuming compounds:
    //   - "十三十四" → "13 14" (instead of ChineseToNumber's "134")
    //   - "十一十二三十四" → "11 12 34" (instead of crate consuming as single number)
    // ChineseToNumber will still be tried as fallback if LTR returns a
    // single result (e.g. "三百五十六" has 2 unit chars but is a single number 356).
    if unit_count >= 2 {
        let ltr_result = parse_left_to_right(segment);
        if !ltr_result.is_empty() {
            return ltr_result;
        }
    }

    // Try full composite number parsing (handles 二十, 三百五十六, etc.).
    // Skip for zero-prefixed multi-char segments — chinese-number 0.7.8
    // panics on these (internal assertion: exp > ChineseExponent::千).
    let is_zero_prefix = segment.starts_with('零') || segment.starts_with('〇');
    if !is_zero_prefix || segment.chars().count() == 1 {
        if let Ok(val) =
            <&str as ChineseToNumber<i64>>::to_number(&segment, ChineseCountMethod::TenThousand)
        {
            return val.to_string();
        }
    }

    // Fallback: greedily parse individual numbers, space-separated.
    // This handles cases like "四五六七八九十" → "4 5 6 7 8 9 10"
    if unit_count > 0 {
        return parse_segment_greedy(segment);
    }

    // Fallback: naive digit-by-digit (handles 二〇二六 → 2026, 三零六 → 306)
    if let Ok(val) = <&str as ChineseToNumber<i64>>::to_number_naive(&segment) {
        return val.to_string();
    }

    // Last resort: manual per-character through DIGIT_MAP
    let mut out = String::with_capacity(segment.len());
    for ch in segment.chars() {
        let mut mapped = false;
        for &(cn, ar) in DIGIT_MAP {
            if ch == cn {
                out.push(ar);
                mapped = true;
                break;
            }
        }
        if !mapped {
            out.push(ch);
        }
    }
    out
}

/// Per-character parse for segments with unit characters.
///
/// Each character is mapped individually (DIGIT_MAP for 0-9, unit chars
/// mapped to their numeric values) and space-separated.
///
/// Only called when the full segment failed composite parsing AND contains
/// unit characters (十百千万亿).  In this case, the segment is NOT a valid
/// single Chinese number, so each character represents a separate digit.
fn parse_segment_greedy(segment: &str) -> String {
    let mut parts: Vec<String> = Vec::new();

    for ch in segment.chars() {
        if let Some(&(_, ar)) = DIGIT_MAP.iter().find(|&&(cn, _)| cn == ch) {
            parts.push(ar.to_string());
        } else {
            match ch {
                '十' => parts.push("10".to_string()),
                '百' => parts.push("100".to_string()),
                '千' => parts.push("1000".to_string()),
                '万' => parts.push("10000".to_string()),
                '亿' => parts.push("100000000".to_string()),
                _ => parts.push(ch.to_string()),
            }
        }
    }

    parts.join(" ")
}

/// Left-to-right longest-prefix matching for compound numbers.
///
/// Walks through the segment, at each position trying to find the longest
/// prefix that parses as a valid Chinese number. Emits each match separated
/// by spaces. Returns an empty string if no multi-number segmentation is found.
///
/// Examples:
/// - "十一十二三十四" → "11 12 13 14"  (4 compounds: 十一 十二 十三 十四)
fn parse_left_to_right(segment: &str) -> String {
    let seg_bytes = segment.len();
    let mut result: Vec<String> = Vec::new();
    let mut start = 0;

    while start < seg_bytes {
        let mut matched = false;
        let mut end = seg_bytes;

        // Try longest prefix first, but reject any prefix where a unit
        // character (十百千万亿) appears more than once — this prevents
        // ChineseToNumber from over-consuming e.g. "十一十二" as 112
        // when it should be two compounds "十一" + "十二" (11 + 12).
        while end > start {
            let sub = &segment[start..end];

            // Unit-repeat check: reject if any unit char appears ≥2 times
            let mut unit_counts = [0u8; 5]; // 十百千万亿
            let mut repeated_unit = false;
            for ch in sub.chars() {
                let idx = match ch {
                    '十' => 0,
                    '百' => 1,
                    '千' => 2,
                    '万' => 3,
                    '亿' => 4,
                    _ => continue,
                };
                unit_counts[idx] += 1;
                if unit_counts[idx] >= 2 {
                    repeated_unit = true;
                    break;
                }
            }
            if !repeated_unit {
                if let Ok(val) =
                    <&str as ChineseToNumber<i64>>::to_number(&sub, ChineseCountMethod::TenThousand)
                {
                    result.push(val.to_string());
                    start = end;
                    matched = true;
                    break;
                }
            }

            // Shrink by one character
            let last_char = sub.chars().last().unwrap();
            end -= last_char.len_utf8();
        }
        if !matched {
            return String::new(); // Signal: not all chars could be consumed
        }
    }

    // Only use LTR result if we got more than one number
    if result.len() > 1 {
        result.join(" ")
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_composite_numbers() {
        assert_eq!(chinese_to_arabic("二十"), "20");
        assert_eq!(chinese_to_arabic("三百五十六"), "356");
        assert_eq!(chinese_to_arabic("一千二百"), "1200");
        assert_eq!(chinese_to_arabic("一万二千三百四十五"), "12345");
        assert_eq!(chinese_to_arabic("十五万"), "150000");
        assert_eq!(chinese_to_arabic("三万零五百"), "30500");
        assert_eq!(chinese_to_arabic("一百零五"), "105");
        assert_eq!(chinese_to_arabic("五十四"), "54");
    }

    #[test]
    fn test_liang() {
        assert_eq!(chinese_to_arabic("两百"), "200");
        assert_eq!(chinese_to_arabic("两亿"), "200000000");
        assert_eq!(chinese_to_arabic("两千五百"), "2500");
    }

    #[test]
    fn test_colloquial() {
        assert_eq!(chinese_to_arabic("二百五"), "250");
    }

    #[test]
    fn test_context_year() {
        assert_eq!(chinese_to_arabic("二〇二六年"), "2026年");
        assert_eq!(
            chinese_to_arabic("今天是二〇二六年六月四日"),
            "今天是2026年6月4日"
        );
    }

    #[test]
    fn test_context_location() {
        assert_eq!(chinese_to_arabic("十五楼"), "15楼");
        assert_eq!(chinese_to_arabic("三零六室"), "306室");
        assert_eq!(chinese_to_arabic("请到十五楼三零六室"), "请到15楼306室");
    }

    #[test]
    fn test_placeholder() {
        assert_eq!(chinese_to_arabic(""), "");
    }

    #[test]
    fn test_unit_digits() {
        assert_eq!(chinese_to_arabic("一"), "1");
        assert_eq!(chinese_to_arabic("二"), "2");
        assert_eq!(chinese_to_arabic("三"), "3");
        assert_eq!(chinese_to_arabic("四"), "4");
        assert_eq!(chinese_to_arabic("五"), "5");
        assert_eq!(chinese_to_arabic("六"), "6");
        assert_eq!(chinese_to_arabic("七"), "7");
        assert_eq!(chinese_to_arabic("八"), "8");
        assert_eq!(chinese_to_arabic("九"), "9");
        assert_eq!(chinese_to_arabic("零"), "0");
        assert_eq!(chinese_to_arabic("〇"), "0");
    }

    #[test]
    fn test_mixed_units() {
        assert_eq!(chinese_to_arabic("一二三"), "123");
        assert_eq!(chinese_to_arabic("四五六"), "456");
        assert_eq!(chinese_to_arabic("七八九"), "789");
        assert_eq!(chinese_to_arabic("一〇八"), "108");
    }

    #[test]
    fn test_idiom_protection() {
        assert_eq!(chinese_to_arabic("一般"), "一般");
        assert_eq!(chinese_to_arabic("一心一意"), "一心一意");
        assert_eq!(chinese_to_arabic("七上八下"), "七上八下");
        assert_eq!(chinese_to_arabic("不三不四"), "不三不四");
        assert_eq!(chinese_to_arabic("三心二意"), "三心二意");
        assert_eq!(chinese_to_arabic("四面八方"), "四面八方");
        assert_eq!(chinese_to_arabic("五颜六色"), "五颜六色");
        assert_eq!(chinese_to_arabic("九牛一毛"), "九牛一毛");
        assert_eq!(chinese_to_arabic("十全十美"), "十全十美");
        assert_eq!(chinese_to_arabic("半斤八两"), "半斤八两");
        assert_eq!(chinese_to_arabic("万无一失"), "万无一失");
    }

    #[test]
    fn test_non_numeric_text() {
        assert_eq!(chinese_to_arabic("hello world"), "hello world");
        assert_eq!(chinese_to_arabic("测试abc"), "测试abc");
    }

    #[test]
    fn test_mixed_text() {
        assert_eq!(chinese_to_arabic("number 一 is 1"), "number 1 is 1");
        assert_eq!(
            chinese_to_arabic("三心二意 is an idiom"),
            "三心二意 is an idiom"
        );
    }

    // ─── Task 4: Fractions / Percentages / Decimals ───────────────────────

    #[test]
    fn test_fraction() {
        assert_eq!(chinese_to_arabic("三分之二"), "2/3");
        assert_eq!(chinese_to_arabic("七分之五"), "5/7");
        assert_eq!(chinese_to_arabic("十分之一"), "1/10");
    }

    #[test]
    fn test_percentage() {
        assert_eq!(chinese_to_arabic("百分之五"), "5%");
        assert_eq!(chinese_to_arabic("百分之百"), "100%");
        assert_eq!(chinese_to_arabic("百分之十"), "10%");
    }

    #[test]
    fn test_per_mille() {
        assert_eq!(chinese_to_arabic("千分之三"), "3‰");
        assert_eq!(chinese_to_arabic("千分之五"), "5‰");
    }

    #[test]
    fn test_decimal() {
        assert_eq!(chinese_to_arabic("三点一四"), "3.14");
        assert_eq!(chinese_to_arabic("零点五"), "0.5");
        assert_eq!(chinese_to_arabic("十二点三四"), "12.34");
        assert_eq!(chinese_to_arabic("一百二十三点四五六"), "123.456");
    }

    #[test]
    fn test_negative_temperature() {
        assert_eq!(chinese_to_arabic("零下五度"), "-5度");
        assert_eq!(chinese_to_arabic("温度零下五摄氏度"), "温度-5摄氏度");
        assert_eq!(chinese_to_arabic("零下十度"), "-10度");
    }

    #[test]
    fn test_fraction_in_context() {
        assert_eq!(chinese_to_arabic("百分之五的用户"), "5%的用户");
        assert_eq!(chinese_to_arabic("三分之二的投票"), "2/3的投票");
        assert_eq!(chinese_to_arabic("百分之十点五"), "10.5%");
    }

    #[test]
    fn test_negative_no_numeral() {
        // 零下 without following numerals should stay as-is
        assert_eq!(chinese_to_arabic("零下"), "零下");
        assert_eq!(chinese_to_arabic("零下度"), "零下度");
    }

    // ─── Task 6: Integration / plan doc scenarios ────────────────────────

    #[test]
    fn test_integration_decimal_in_context() {
        assert_eq!(
            chinese_to_arabic("圆周率约等于三点一四一五九"),
            "圆周率约等于3.14159"
        );
    }

    #[test]
    fn test_integration_composite_in_context() {
        assert_eq!(chinese_to_arabic("我有一百二十三个苹果"), "我有123个苹果");
        assert_eq!(
            chinese_to_arabic("这个月工资两万五千三百"),
            "这个月工资25300"
        );
    }

    #[test]
    fn test_integration_bpe_spaces() {
        // BPE space handling: SentencePiece inserts spaces between CJK tokens
        // print_transcription() strips these via text.replace(' ', "").
        // Here we test chinese_to_arabic directly (no BPE stripping in that path).
        // BPE-stripped input should convert correctly:
        assert_eq!(chinese_to_arabic("二〇二六年"), "2026年");
        assert_eq!(chinese_to_arabic("十五楼"), "15楼");
    }

    #[test]
    fn test_format_transcription_dedup_double_comma() {
        // User-reported: "好像不错啊，，你说呢？" → dedup double comma
        assert_eq!(
            format_transcription("好像不错啊，，你说呢？"),
            "好像不错啊，你说呢？"
        );
    }

    #[test]
    fn test_format_transcription_dedup_double_qmark() {
        // User-reported: "你说呢？？" → dedup double question mark
        assert_eq!(format_transcription("你说呢？？"), "你说呢？");
    }

    #[test]
    fn test_format_transcription_dedup_double_period() {
        // User-reported: double period → single period
        assert_eq!(format_transcription("真的吗。。"), "真的吗。");
    }

    #[test]
    fn test_format_transcription_with_numeral() {
        // End-to-end: dedup + numeral conversion
        assert_eq!(
            format_transcription("在二 〇 二 六 年，，终 于。"),
            "在2026年，终于。"
        );
    }

    #[test]
    fn test_integration_print_transcription_bpe() {
        // Test that print_transcription handles BPE-spaced text.
        // This simulates real X-ASR streaming output with SentencePiece spaces.
        // We can't capture stdout in a unit test easily, so we verify the
        // internal normalization logic indirectly via chinese_to_arabic.
        let bpe_spaced = "二 〇 二 六 年";
        let normalized = bpe_spaced.replace(' ', "");
        assert_eq!(chinese_to_arabic(&normalized), "2026年");

        let bpe_location = "十 五 楼";
        let normalized = bpe_location.replace(' ', "");
        assert_eq!(chinese_to_arabic(&normalized), "15楼");
    }

    #[test]
    fn test_idiom_heuristic_surrounded_by_cjk() {
        // Single-digit segments between CJK chars should NOT be converted
        // (they're almost always part of idioms/compounds).
        assert_eq!(chinese_to_arabic("四仰八叉"), "四仰八叉");
        assert_eq!(chinese_to_arabic("乱七八糟"), "乱七八糟");
        assert_eq!(chinese_to_arabic("举一反三"), "举一反三");
        // Single-digit with anchor should still convert
        assert_eq!(chinese_to_arabic("在二楼"), "在2楼");
        // Single-digit between non-CJK should still convert
        assert_eq!(chinese_to_arabic("number 一"), "number 1");
    }

    // ─── Greedy parse: segments with units, space-separated ─────────────

    #[test]
    fn test_segment_with_units_space_separated() {
        // Composite fails + has units → per-character with spaces
        assert_eq!(chinese_to_arabic("四五六七八九十"), "4 5 6 7 8 9 10");
    }

    #[test]
    fn test_segment_composite_still_works() {
        // Composite succeeds → single Arabic number (no spaces)
        assert_eq!(chinese_to_arabic("十六"), "16");
        assert_eq!(chinese_to_arabic("二十一"), "21");
        assert_eq!(chinese_to_arabic("一百二十三"), "123");
        assert_eq!(chinese_to_arabic("十五"), "15");
    }

    #[test]
    fn test_segment_with_units_partial_composite() {
        // "五十六" is a valid composite number (56) — stays as single number
        assert_eq!(chinese_to_arabic("五十六"), "56");
        // "八九十" is not a valid composite — per-character with spaces
        assert_eq!(chinese_to_arabic("八九十"), "8 9 10");
        // "九十" is a valid composite number (90)
        assert_eq!(chinese_to_arabic("九十"), "90");
    }

    #[test]
    fn test_segment_with_units_in_context() {
        // Integration: space-separated numbers in sentence context
        assert_eq!(
            chinese_to_arabic("数字四五六七八九十结束"),
            "数字4 5 6 7 8 9 10结束"
        );
    }

    // ─── Fix: BPE collapsing for compound numbers (Case 1) ──────────────

    #[test]
    fn test_bpe_collapse_eleven() {
        // "十 一" (BPE-spaced) → CJK spaces collapsed → "十一" → 11
        // format_transcription goes through normalize_bpe_text which
        // now removes all CJK↔CJK spaces (no unit↔digit exception).
        assert_eq!(format_transcription("十 一"), "11");
    }

    #[test]
    fn test_bpe_collapse_compound_numbers() {
        // User's exact case: speaking "十一 十二 三十四"
        // ASR BPE output: "十 一 十 二 三 十 四"
        // After BPE collapse: "十一十二三十四" (7 chars, not 8!)
        // LTR matching: "11 12 34" (十一=11, 十二=12, 三十四=34)
        assert_eq!(chinese_to_arabic("十一十二三十四"), "11 12 34");
    }

    #[test]
    fn test_bpe_collapse_compound_format_transcription() {
        // Same input through the full format_transcription pipeline.
        // format_transcription goes through chinese_to_arabic on each
        // whitespace-separated segment (not the BPE-collapsed whole).
        assert_eq!(
            format_transcription("十 一 十 二 十 三 十 四"),
            "11 12 13 14"
        );
    }

    #[test]
    fn test_bpe_collapse_single_compound() {
        // Simple compounds still work after BPE collapse
        assert_eq!(format_transcription("十 六"), "16");
        assert_eq!(format_transcription("十 五"), "15");
        assert_eq!(format_transcription("二 十 一"), "21");
    }

    /// Test the full `format_transcription` pipeline on BPE-spaced ASR output.
    ///
    /// This is the function called on BPE-spaced ASR output in the
    /// progressive (real-time) path. It must handle BPE-spaced Chinese text
    /// and produce correctly converted Arabic numerals + time expressions.
    #[test]
    fn test_format_transcription_pipeline_bpe_inputs() {
        // Number sequences (BPE-spaced individual chars, collapsed into compounds)
        assert_eq!(
            format_transcription("十 一 十 二 十 三 十 四 十 五"),
            "11 12 13 14 15"
        );
        assert_eq!(format_transcription("十 二 十 三 十 四"), "12 13 14");
        assert_eq!(format_transcription("一 十 二 十 三 十 四"), "12 13 14");

        // Time expressions (点 with BPE spaces)
        assert_eq!(format_transcription("九 点 一 十"), "9:10");
        assert_eq!(format_transcription("九 点 十 分"), "9:10");
        assert_eq!(format_transcription("九 点 一 十 了"), "9:10了");
        assert_eq!(format_transcription("九 点 一 十 二"), "9:12");
        assert_eq!(format_transcription("九 点 十 二"), "9:12");

        // Decimal (individual digits after 点)
        assert_eq!(format_transcription("零 点 一 二"), "0.12");
        assert_eq!(format_transcription("九 点 一 二"), "9.12");

        // Mixed time
        assert_eq!(format_transcription("九 点 三 十 四"), "9:34");
        assert_eq!(format_transcription("九 点 零 二"), "9:02");
        assert_eq!(format_transcription("九 点 零 二 零"), "9.020");

        // Single char 十 after 点 — should be 10 minutes, not decimal
        assert_eq!(format_transcription("九 点 十"), "9:10");
        assert_eq!(format_transcription("九点十"), "9:10");

        // 一十 after 点 should also work (handled by existing logic)
        assert_eq!(format_transcription("九 点 一 十"), "9:10");

        // 时/十 ASR 同音补偿: "九点一时" → "9:10"
        assert_eq!(format_transcription("九点一时"), "9:10");
        assert_eq!(format_transcription("九 点 一 时"), "9:10");

        // BPE-spaced compound: 十二九点十二 → should give "12 9:12"
        assert_eq!(format_transcription("一 十 二 九 点 十 二"), "12 9:12");
    }

    // ─── Fix: Left-to-right matching (multi-compound) ──────────────────

    #[test]
    fn test_ltr_multiple_compounds() {
        // "十一十二三十四" = 十一(11) + 十二(12) + 三十四(34)
        // Note: 7 chars (21 bytes), NOT 8 chars — there is no "十三"+"十四"
        assert_eq!(chinese_to_arabic("十一十二三十四"), "11 12 34");
        assert_eq!(chinese_to_arabic("十二"), "12");
        // "十三十四" = 十三(13) + 十四(14) → 4 chars (12 bytes)
        assert_eq!(chinese_to_arabic("十三十四"), "13 14");
    }

    #[test]
    fn test_ltr_does_not_affect_single_unit() {
        // Single-unit segments still use greedy (not LTR):
        // "四五六七八九十" → 1 unit (十) → greedy → unchanged
        assert_eq!(chinese_to_arabic("四五六七八九十"), "4 5 6 7 8 9 10");
        assert_eq!(chinese_to_arabic("八九十"), "8 9 10");
    }

    // ─── Fix: Time vs Decimal post-点 (matching 豆包 behavior) ─────────

    /// 豆包输入法所有示例的完整对照测试
    #[test]
    fn test_doubao_all_examples() {
        // 小数：个位数序列
        assert_eq!(chinese_to_arabic("九点一二"), "9.12");
        assert_eq!(chinese_to_arabic("九点三四"), "9.34");

        // 时间：复合数字 → < 60
        assert_eq!(chinese_to_arabic("九点一十二"), "9:12");
        assert_eq!(chinese_to_arabic("九点十二"), "9:12");
        assert_eq!(chinese_to_arabic("九点三十四"), "9:34");

        // 时间：零前缀 + 2 字符
        assert_eq!(chinese_to_arabic("九点零二"), "9:02");

        // 小数：零前缀 + 3 字符
        assert_eq!(chinese_to_arabic("九点零二零"), "9.020");
    }

    #[test]
    fn test_decimal_individual_digits() {
        assert_eq!(chinese_to_arabic("三点一四"), "3.14");
        assert_eq!(chinese_to_arabic("九点一二"), "9.12");
        assert_eq!(chinese_to_arabic("九点三四"), "9.34");
    }

    #[test]
    fn test_decimal_single_digit_after_dian() {
        // Single char after 点 is always decimal
        assert_eq!(chinese_to_arabic("零点五"), "0.5");
        assert_eq!(chinese_to_arabic("三点一"), "3.1");
        assert_eq!(chinese_to_arabic("九点五"), "9.5");
    }

    #[test]
    fn test_time_compound_number() {
        // 九点十二 → time (compound 十二 < 60)
        assert_eq!(chinese_to_arabic("九点十二"), "9:12");
        assert_eq!(chinese_to_arabic("九点一十二"), "9:12");
        // User-reported cases: 九点一十 → should be 9:10
        assert_eq!(chinese_to_arabic("九点一十"), "9:10");
        assert_eq!(chinese_to_arabic("九点一十了"), "9:10了");
        assert_eq!(chinese_to_arabic("九点十分"), "9:10");
    }

    #[test]
    fn test_time_zero_prefix() {
        assert_eq!(chinese_to_arabic("九点零二"), "9:02");
    }

    #[test]
    fn test_decimal_three_chars_no_time() {
        assert_eq!(chinese_to_arabic("九点零二零"), "9.020");
    }

    #[test]
    fn test_time_ends_with_分() {
        assert_eq!(chinese_to_arabic("九点十分"), "9:10");
        assert_eq!(chinese_to_arabic("九点零五分"), "9:05");
        assert_eq!(chinese_to_arabic("九点二十五分"), "9:25");
    }

    #[test]
    fn test_time_with_分_in_context() {
        assert_eq!(chinese_to_arabic("现在是九点二十五分"), "现在是9:25");
        assert_eq!(chinese_to_arabic("我九点十分到"), "我9:10到");
    }

    #[test]
    fn test_mixed_decimal_with_non_digit() {
        // "九点一十了" → frac="一十" → time → "9:10了"
        // Before fix: "9.1十了" (broken)
        assert_eq!(chinese_to_arabic("九点一十了"), "9:10了");
    }

    #[test]
    fn test_decimal_does_not_break_pi() {
        assert_eq!(chinese_to_arabic("三点一四一五九"), "3.14159");
    }

    #[test]
    fn test_decimal_does_not_break_percentage() {
        // 百分之... still handled before 点 handler
        assert_eq!(chinese_to_arabic("百分之十点五"), "10.5%");
        assert_eq!(chinese_to_arabic("百分之五"), "5%");
    }

    #[test]
    fn test_decimal_does_not_break_fraction() {
        assert_eq!(chinese_to_arabic("十分之一"), "1/10");
        assert_eq!(chinese_to_arabic("三分之二"), "2/3");
    }
}
