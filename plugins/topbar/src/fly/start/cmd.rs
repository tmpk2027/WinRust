//! Start search keyword commands, in the Smooth launcher's spirit: `timer 10` sets the island timer,
//! `calc 1+2` (or a bare `1+2`) shows the result (Enter copies it), `gh` / `yt` / `web` plus words
//! open a web search, and so do the bangs `!gh` / `!yt` / `!b` (Bilibili) / `!zh` (Zhihu) /
//! `wiki` / `maps` / `so` / `crates` (GlassDrift-style site shortcuts, own code). `pomodoro [min]`
//! starts a focus timer on the island (25 minutes by default).
//! A command is one synthetic row at the top of the results; anything else searches apps as before,
//! and the app and file results under a command row stay as they were.
//! The calculator is a small hand-written parser for + - * / % ^, brackets, sqrt() and the
//! constants pi and e only: nothing is evaluated as code, and a malformed expression is
//! simply not a command.

use super::*;

/// A parsed command: the row's label and its action, carried in the row's path as `cmd:...`.
pub(in crate::fly) struct Cmd {
    pub(in crate::fly) label: String,
    pub(in crate::fly) action: String,
}

/// The command `q` asks for, if it is one.
pub(in crate::fly) fn parse_command(q: &str) -> Option<Cmd> {
    if let Some(done) = super::convert::convert(q) {
        return Some(match done {
            Ok((v, name)) => {
                let r = format!("{} {name}", fmt_num(v));
                Cmd { label: format!("= {r}"), action: format!("cmd:calc:{r}") }
            }
            Err(code) => Cmd {
                label: tf!("Курс {code} загружается… попробуйте ещё раз", "Fetching the {code} rate… try again in a moment", zh: "正在获取 {code} 汇率，稍后再试", tw: "正在取得 {code} 匯率，稍後再試", es: "Obteniendo el tipo {code}… inténtalo de nuevo", uk: "Курс {code} завантажується… спробуйте ще раз"),
                action: "cmd:calc:".into(),
            },
        });
    }
    // a bare expression ("1+2", "sqrt(9)+1", "2^10") is a calculation without the calc word:
    // it must carry an operator (or sqrt) and parse whole, so plain words, file names and a
    // lone number keep searching apps and files exactly as before
    let q = q.trim();
    if bare_expr(q) {
        if let Some(v) = eval(q) {
            let r = fmt_num(v);
            return Some(Cmd { label: format!("= {r}"), action: format!("cmd:calc:{r}") });
        }
    }
    if q.eq_ignore_ascii_case("pomodoro") || q == "番茄钟" {
        return Some(Cmd { label: t!("Фокус-таймер на 25 мин", "Focus timer for 25 min", zh: "番茄钟 25 分钟", tw: "番茄鐘 25 分鐘", es: "Temporizador de enfoque de 25 min", uk: "Фокус-таймер на 25 хв", fr: "Minuteur de concentration de 25 min", de: "Fokus-Timer für 25 Min.", tr: "25 dakikalık odak zamanlayıcısı").into(), action: "cmd:timer:1500".into() });
    }
    let (head, rest) = q.split_once(char::is_whitespace)?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    match head.to_ascii_lowercase().as_str() {
        "timer" | "pomodoro" => {
            let mins: f64 = rest.trim_end_matches(['m', 'M']).trim().trim_end_matches("分钟").trim().parse().ok()?;
            if !mins.is_finite() || mins <= 0.0 || mins > 120.0 {
                return None;
            }
            let secs = (mins * 60.0).round() as u64;
            if secs == 0 {
                return None;
            }
            let m = fmt_num(mins);
            Some(Cmd {
                label: tf!("Таймер на {m} мин", "Timer for {m} min", zh: "设 {m} 分钟计时", tw: "設定 {m} 分鐘計時", es: "Temporizador de {m} min", uk: "Таймер на {m} хв", fr: "Minuteur de {m} min", de: "Timer für {m} Min.", tr: "{m} dakikalık zamanlayıcı"),
                action: format!("cmd:timer:{secs}"),
            })
        }
        "calc" => {
            let v = eval(rest)?;
            let r = fmt_num(v);
            Some(Cmd { label: format!("= {r}"), action: format!("cmd:calc:{r}") })
        }
        "gh" | "!gh" => Some(web(tf!("Поиск на GitHub: {rest}", "Search GitHub for {rest}", zh: "在 GitHub 搜索：{rest}", tw: "在 GitHub 搜尋：{rest}", es: "Buscar en GitHub: {rest}", uk: "Пошук на GitHub: {rest}", fr: "Rechercher sur GitHub : {rest}", de: "Auf GitHub suchen: {rest}", tr: "GitHub'da ara: {rest}"), "https://github.com/search?q=", rest)),
        "yt" | "!yt" => Some(web(tf!("Поиск на YouTube: {rest}", "Search YouTube for {rest}", zh: "在 YouTube 搜索：{rest}", tw: "在 YouTube 搜尋：{rest}", es: "Buscar en YouTube: {rest}", uk: "Пошук на YouTube: {rest}", fr: "Rechercher sur YouTube : {rest}", de: "Auf YouTube suchen: {rest}", tr: "YouTube'da ara: {rest}"), "https://www.youtube.com/results?search_query=", rest)),
        "!b" => Some(web(tf!("Поиск на Bilibili: {rest}", "Search Bilibili for {rest}", ja: "Bilibiliで検索: {rest}", pt: "Pesquisar no Bilibili: {rest}", zh: "在哔哩哔哩搜索：{rest}", cs: "Hledat na Bilibili: {rest}", es: "Buscar en Bilibili: {rest}", de: "Auf Bilibili suchen: {rest}", fr: "Rechercher sur Bilibili : {rest}", tr: "Bilibili'de ara: {rest}", tw: "在嗶哩嗶哩搜尋：{rest}", ko: "Bilibili에서 검색: {rest}", uk: "Пошук на Bilibili: {rest}"), "https://search.bilibili.com/all?keyword=", rest)),
        "!zh" => Some(web(tf!("Поиск на Zhihu: {rest}", "Search Zhihu for {rest}", ja: "Zhihuで検索: {rest}", pt: "Pesquisar no Zhihu: {rest}", zh: "在知乎搜索：{rest}", cs: "Hledat na Zhihu: {rest}", es: "Buscar en Zhihu: {rest}", de: "Auf Zhihu suchen: {rest}", fr: "Rechercher sur Zhihu : {rest}", tr: "Zhihu'da ara: {rest}", tw: "在知乎搜尋：{rest}", ko: "Zhihu에서 검색: {rest}", uk: "Пошук на Zhihu: {rest}"), "https://www.zhihu.com/search?type=content&q=", rest)),
        "wiki" | "!wiki" => Some(web(tf!("Поиск в Википедии: {rest}", "Search Wikipedia for {rest}", zh: "在维基百科搜索：{rest}", tw: "在維基百科搜尋：{rest}", es: "Buscar en Wikipedia: {rest}", uk: "Пошук у Вікіпедії: {rest}", fr: "Rechercher sur Wikipédia : {rest}", de: "Auf Wikipedia suchen: {rest}", tr: "Vikipedi'de ara: {rest}"), "https://zh.wikipedia.org/w/index.php?search=", rest)),
        "maps" | "!maps" => Some(web(tf!("Поиск на картах: {rest}", "Search Maps for {rest}", zh: "在地图搜索：{rest}", tw: "在地圖搜尋：{rest}", es: "Buscar en Mapas: {rest}", uk: "Пошук на картах: {rest}", fr: "Rechercher dans Maps : {rest}", de: "In Maps suchen: {rest}", tr: "Haritalar'da ara: {rest}"), "https://www.google.com/maps/search/?api=1&query=", rest)),
        "so" | "!so" => Some(web(tf!("Поиск на Stack Overflow: {rest}", "Search Stack Overflow for {rest}", zh: "在 Stack Overflow 搜索：{rest}", tw: "在 Stack Overflow 搜尋：{rest}", es: "Buscar en Stack Overflow: {rest}", uk: "Пошук на Stack Overflow: {rest}", fr: "Rechercher sur Stack Overflow : {rest}", de: "Auf Stack Overflow suchen: {rest}", tr: "Stack Overflow'da ara: {rest}"), "https://stackoverflow.com/search?q=", rest)),
        "crates" | "!crates" => Some(web(tf!("Поиск на crates.io: {rest}", "Search crates.io for {rest}", zh: "在 crates.io 搜索：{rest}", tw: "在 crates.io 搜尋：{rest}", es: "Buscar en crates.io: {rest}", uk: "Пошук на crates.io: {rest}", fr: "Rechercher sur crates.io : {rest}", de: "Auf crates.io suchen: {rest}", tr: "crates.io'da ara: {rest}"), "https://crates.io/search?q=", rest)),
        "web" => Some(web(tf!("Поиск в интернете: {rest}", "Search the web for {rest}", zh: "网页搜索：{rest}", tw: "網頁搜尋：{rest}", es: "Buscar en la web: {rest}", uk: "Пошук в інтернеті: {rest}", fr: "Rechercher sur le web : {rest}", de: "Im Web suchen: {rest}", tr: "Web'de ara: {rest}"), "https://www.google.com/search?q=", rest)),
        _ => None,
    }
}

/// Whether `q` looks like a bare calculation: an operator (or sqrt) is present and every
/// character belongs to an expression, so a file name or a sentence never qualifies.
fn bare_expr(q: &str) -> bool {
    let lower = q.to_ascii_lowercase();
    let has_op = q.chars().any(|c| matches!(c, '+' | '*' | '/' | '%' | '^' | '×' | '÷' | '＋'))
        || q.chars().skip(1).any(|c| c == '-') || q.contains('−') || lower.contains("sqrt");
    has_op && q.chars().all(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || matches!(c, '+' | '-' | '*' | '/' | '%' | '^' | '(' | ')' | '.' | ',' | '×' | '÷' | '＋' | '－' | '−' | '（' | '）' | '，' | 'π'))
}

fn web(label: String, base: &str, q: &str) -> Cmd {
    Cmd { label, action: format!("cmd:url:{base}{}", encode(q)) }
}

/// Percent-encoding for a search query: unreserved characters stay, everything else is %XX of its UTF-8.
fn encode(q: &str) -> String {
    let mut out = String::new();
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Runs a command row's action. None: not a command path, the caller opens it as an app as before.
pub(in crate::fly) unsafe fn run_command(path: &str) -> Option<bool> {
    let rest = path.strip_prefix("cmd:")?;
    if let Some(secs) = rest.strip_prefix("timer:") {
        if let Ok(secs) = secs.parse() {
            crate::island::set_timer(secs);
        }
    } else if let Some(result) = rest.strip_prefix("calc:") {
        crate::hist::set_text(FH.get(), result);
        crate::island::toast(&tf!("Скопировано: {result}", "Copied: {result}", zh: "已复制：{result}", tw: "已複製：{result}", es: "Copiado: {result}", uk: "Скопійовано: {result}", fr: "Copié : {result}", de: "Kopiert: {result}", tr: "Kopyalandı: {result}"));
    } else if let Some(url) = rest.strip_prefix("url:") {
        open(&wide(url));
    }
    Some(true)
}

/// A number as the row shows it: whole numbers without a tail, the rest trimmed to 10 decimal places.
fn fmt_num(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return (v as i64).to_string();
    }
    let s = format!("{v:.10}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// + - * / % ^ with brackets, unary signs, sqrt() and the constants pi and e, over decimal
/// numbers. None for anything else.
fn eval(src: &str) -> Option<f64> {
    let norm: String = src.chars().map(|c| match c {
        '×' | '✕' => '*',
        '÷' => '/',
        '－' | '−' => '-',
        '＋' => '+',
        '（' => '(',
        '）' => ')',
        '，' => ',',
        c => c,
    }).collect::<String>().replace('π', "pi");
    if norm.len() > 100 {
        return None;
    }
    let chars: Vec<char> = norm.chars().filter(|c| !c.is_whitespace()).collect();
    let mut p = Parser { chars: &chars, at: 0, depth: 0 };
    let v = p.expr()?;
    (p.at == chars.len() && v.is_finite()).then_some(v)
}

struct Parser<'a> {
    chars: &'a [char],
    at: usize,
    depth: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while matches!(self.peek(), Some('+' | '-')) {
            let op = self.peek()?;
            self.at += 1;
            let rhs = self.term()?;
            v = if op == '+' { v + rhs } else { v - rhs };
        }
        Some(v)
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        while matches!(self.peek(), Some('*' | '/' | '%')) {
            let op = self.peek()?;
            self.at += 1;
            let rhs = self.unary()?;
            if op != '*' && rhs == 0.0 {
                return None;
            }
            v = match op {
                '*' => v * rhs,
                '/' => v / rhs,
                _ => v % rhs,
            };
        }
        Some(v)
    }
    fn unary(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 32 {
            return None;
        }
        let v = match self.peek()? {
            '-' => {
                self.at += 1;
                -self.unary()?
            }
            '+' => {
                self.at += 1;
                self.unary()?
            }
            _ => self.power()?,
        };
        self.depth -= 1;
        Some(v)
    }
    /// A power binds tighter than a unary sign (-2^2 is -(2^2)) and associates to the right
    /// (2^3^2 is 2^(3^2)); the exponent may itself carry a sign (2^-2).
    fn power(&mut self) -> Option<f64> {
        let base = self.atom()?;
        if self.peek() == Some('^') {
            self.at += 1;
            let exp = self.unary()?;
            let v = base.powf(exp);
            return v.is_finite().then_some(v);
        }
        Some(base)
    }
    fn atom(&mut self) -> Option<f64> {
        match self.peek()? {
            '(' => {
                self.at += 1;
                let v = self.expr()?;
                if self.peek() != Some(')') {
                    return None;
                }
                self.at += 1;
                Some(v)
            }
            c if c.is_ascii_alphabetic() => {
                let start = self.at;
                while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                    self.at += 1;
                }
                let word: String = self.chars[start..self.at].iter().collect::<String>().to_ascii_lowercase();
                match word.as_str() {
                    "pi" => Some(std::f64::consts::PI),
                    "e" => Some(std::f64::consts::E),
                    "sqrt" => {
                        if self.peek() != Some('(') {
                            return None;
                        }
                        self.at += 1;
                        let v = self.expr()?;
                        if self.peek() != Some(')') || v < 0.0 {
                            return None;
                        }
                        self.at += 1;
                        Some(v.sqrt())
                    }
                    _ => None,
                }
            }
            _ => self.number(),
        }
    }
    fn number(&mut self) -> Option<f64> {
        let start = self.at;
        let mut dot = false;
        while let Some(c) = self.peek() {
            match c {
                '0'..='9' => self.at += 1,
                '.' | ',' if !dot => {
                    dot = true;
                    self.at += 1;
                }
                _ => break,
            }
        }
        if self.at == start {
            return None;
        }
        let text: String = self.chars[start..self.at].iter().collect::<String>().replace(',', ".");
        text.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calculator_only_does_arithmetic() {
        assert_eq!(eval("1+2"), Some(3.0));
        assert_eq!(eval("2*(3+4)/7"), Some(2.0));
        assert_eq!(eval("-5 % 3"), Some(-2.0));
        assert_eq!(eval("1.5×2＋0.5"), Some(3.5));
        assert_eq!(eval("1/0"), None);
        assert_eq!(eval("1+"), None);
        assert_eq!(eval("(1+2"), None);
        assert_eq!(eval("1;2"), None);
        assert_eq!(eval("pow(2,3)"), None);
        assert_eq!(eval(""), None);
        assert_eq!(eval("2^10"), Some(1024.0));
        assert_eq!(eval("2^3^2"), Some(512.0), "right-associative");
        assert_eq!(eval("-2^2"), Some(-4.0));
        assert_eq!(eval("2^-2"), Some(0.25));
        assert_eq!(eval("sqrt(9)+sqrt(16)"), Some(7.0));
        assert_eq!(eval("sqrt(-1)"), None);
        assert_eq!(eval("sqrt 9"), None);
        assert!((eval("pi").unwrap() - std::f64::consts::PI).abs() < 1e-12);
        assert!((eval("2*e").unwrap() - 2.0 * std::f64::consts::E).abs() < 1e-12);
        assert!((eval("π/2").unwrap() - std::f64::consts::PI / 2.0).abs() < 1e-12);
        assert_eq!(eval("hello"), None);
        assert_eq!(eval("e2"), None);
        assert_eq!(fmt_num(3.0), "3");
        assert_eq!(fmt_num(0.1 + 0.2), "0.3");
        assert_eq!(fmt_num(-0.0), "0");
    }

    #[test]
    fn keyword_commands_parse_and_the_rest_does_not() {
        let t = parse_command("timer 10").unwrap();
        assert_eq!(t.action, "cmd:timer:600");
        assert_eq!(parse_command("timer 1.5").unwrap().action, "cmd:timer:90");
        assert!(parse_command("timer 0").is_none());
        assert!(parse_command("timer abc").is_none());
        assert!(parse_command("timer").is_none());
        let c = parse_command("calc 1+2*3").unwrap();
        assert_eq!((c.label.as_str(), c.action.as_str()), ("= 7", "cmd:calc:7"));
        assert!(parse_command("calc 1/0").is_none());
        assert_eq!(parse_command("gh rust gui").unwrap().action, "cmd:url:https://github.com/search?q=rust%20gui");
        assert!(parse_command("yt 猫").unwrap().action.contains("%E7%8C%AB"));
        assert!(parse_command("web hello").unwrap().action.starts_with("cmd:url:https://www.google.com/search?q=hello"));
        assert!(parse_command("chrome").is_none());
        assert!(parse_command("gh").is_none());
        // bangs: the new ones, and !gh / !yt beside the plain words
        assert_eq!(parse_command("!b 猫").unwrap().action, "cmd:url:https://search.bilibili.com/all?keyword=%E7%8C%AB");
        assert!(parse_command("!zh rust").unwrap().action.starts_with("cmd:url:https://www.zhihu.com/search?type=content&q=rust"));
        assert_eq!(parse_command("!gh rust").unwrap().action, parse_command("gh rust").unwrap().action);
        assert_eq!(parse_command("!yt rust").unwrap().action, parse_command("yt rust").unwrap().action);
        assert!(parse_command("!b").is_none());
        assert!(parse_command("wiki rust").unwrap().action.contains("wikipedia.org"));
        assert!(parse_command("maps 北京").unwrap().action.contains("google.com/maps"));
        assert!(parse_command("so rust gui").unwrap().action.contains("stackoverflow.com"));
        assert!(parse_command("crates serde").unwrap().action.contains("crates.io"));
        assert_eq!(parse_command("pomodoro").unwrap().action, "cmd:timer:1500");
        assert_eq!(parse_command("pomodoro 50").unwrap().action, "cmd:timer:3000");
        // bare expressions calculate; words, file names and lone numbers do not
        assert_eq!(parse_command("1+2*3").unwrap().action, "cmd:calc:7");
        assert_eq!(parse_command("1 + 2").unwrap().action, "cmd:calc:3");
        assert_eq!(parse_command("sqrt(81)").unwrap().action, "cmd:calc:9");
        assert_eq!(parse_command("2^8").unwrap().action, "cmd:calc:256");
        assert!(parse_command("42").is_none());
        assert!(parse_command("report-2026").is_none(), "a file name is not a calculation");
        assert!(parse_command("hello world").is_none());
        assert!(parse_command("1+").is_none());
    }
}
