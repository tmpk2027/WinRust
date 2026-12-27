//! What each step kind is called, and what its prompt asks for.
use super::model::Kind;
use winrust_common::t;

pub(super) fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Open => t!("Открыть программу/файл", "Open program/file", zh: "打开程序/文件", tw: "開啟程式/檔案"),
        Kind::Wait => t!("Ждать (мс)", "Wait (ms)", zh: "等待（毫秒）", tw: "等待（毫秒）"),
        Kind::Type => t!("Ввести текст", "Type text", zh: "输入文本", tw: "輸入文字"),
        Kind::Keys => t!("Клавиши", "Keys", zh: "按键组合", tw: "按鍵組合"),
        Kind::Url => t!("Открыть сайт", "Open website", zh: "打开网址", tw: "開啟網址"),
        Kind::Copy => t!("Копировать текст", "Copy text", zh: "复制文本", tw: "複製文字"),
    }
}

pub(super) fn kind_hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Open => t!("Путь к программе или файлу; аргументы после « | »", "Path to a program or file; arguments after ' | '", zh: "程序或文件路径；参数写在「 | 」后面", tw: "程式或檔案路徑；參數寫在「 | 」後面"),
        Kind::Wait => t!("Сколько ждать, в миллисекундах (1000 = секунда)", "How long to wait, in milliseconds (1000 = a second)", zh: "等待多少毫秒（1000 = 1 秒）", tw: "等待多少毫秒（1000 = 1 秒）"),
        Kind::Type => t!("Текст, который будет напечатан в активном окне", "Text typed into the foreground window", zh: "要输入到当前窗口的文本", tw: "要輸入到目前視窗的文字"),
        Kind::Keys => t!("Сочетание клавиш, например ctrl+shift+s", "A key combination, e.g. ctrl+shift+s", zh: "按键组合，例如 ctrl+shift+s", tw: "按鍵組合，例如 ctrl+shift+s"),
        Kind::Url => t!("Адрес сайта, например example.com", "A web address, e.g. example.com", zh: "网址，例如 example.com", tw: "網址，例如 example.com"),
        Kind::Copy => t!("Текст, который попадёт в буфер обмена", "Text put on the clipboard", zh: "要复制到剪贴板的文本", tw: "要複製到剪貼簿的文字"),
    }
}

/// The short name on the "+" buttons under the step list.
pub(super) fn kind_short(kind: Kind) -> &'static str {
    match kind {
        Kind::Open => t!("Программа", "Program", zh: "程序", tw: "程式"),
        Kind::Wait => t!("Ждать", "Wait", zh: "等待", tw: "等待"),
        Kind::Type => t!("Текст", "Type", zh: "输入", tw: "輸入"),
        Kind::Keys => t!("Клавиши", "Keys", zh: "按键", tw: "按鍵"),
        Kind::Url => t!("Сайт", "Website", zh: "网址", tw: "網址"),
        Kind::Copy => t!("Копировать", "Copy", zh: "复制", tw: "複製"),
    }
}
