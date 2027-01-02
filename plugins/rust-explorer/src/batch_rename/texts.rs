//! The words of the batch rename window.
use super::layout::FIELDS;
use super::plan::{Case, Problem};
use crate::*;

pub(super) fn labels() -> [&'static str; FIELDS] {
    [t!("Новое имя", "New name", ja: "新しい名前", pt: "Novo nome", zh: "新名称", es: "Nuevo nombre", de: "Neuer Name", fr: "Nouveau nom", tr: "Yeni ad", tw: "新名稱", ko: "새 이름", uk: "Нове ім'я"),
        t!("Найти", "Find", ja: "検索する文字列", pt: "Localizar", zh: "查找内容", es: "Buscar", de: "Suchen nach", fr: "Rechercher", tr: "Bul", tw: "尋找", ko: "찾을 내용", uk: "Знайти"),
        t!("Заменить на", "Replace with", ja: "置換後の文字列", pt: "Substituir por", zh: "替换为", es: "Reemplazar por", de: "Ersetzen durch", fr: "Remplacer par", tr: "Şununla değiştir", tw: "取代為", ko: "바꿀 내용", uk: "Замінити на"),
        t!("Префикс", "Prefix", ja: "接頭辞", pt: "Prefixo", zh: "前缀", es: "Prefijo", de: "Präfix", fr: "Préfixe", tr: "Önek", tw: "前綴", ko: "접두사", uk: "Префікс"),
        t!("Суффикс", "Suffix", ja: "接尾辞", pt: "Sufixo", zh: "后缀", es: "Sufijo", de: "Suffix", fr: "Suffixe", tr: "Sonek", tw: "後綴", ko: "접미사", uk: "Суфікс"),
        t!("Расширение", "Extension", ja: "拡張子", pt: "Extensão", zh: "扩展名", es: "Extensión", de: "Erweiterung", fr: "Extension", tr: "Uzantı", tw: "副檔名", ko: "확장자", uk: "Розширення"),
        t!("Начало", "Start", ja: "開始", pt: "Início", zh: "起始", es: "Inicio", de: "Start", fr: "Début", tr: "Başlangıç", tw: "起始", ko: "시작", uk: "Початок"),
        t!("Знаков", "Digits", ja: "桁数", pt: "Dígitos", zh: "位数", es: "Dígitos", de: "Stellen", fr: "Chiffres", tr: "Basamak", tw: "位數", ko: "자릿수", uk: "Знаків")]
}

pub(super) fn case_text(case: Case) -> String {
    let value = match case {
        Case::Keep => t!("без изменения", "keep", ja: "そのまま", pt: "manter", zh: "不变", es: "sin cambio", de: "unverändert", fr: "inchangée", tr: "değiştirme", tw: "不變", ko: "그대로", uk: "без змін"),
        Case::Lower => t!("строчные", "lowercase", ja: "小文字", pt: "minúsculas", zh: "小写", es: "minúsculas", de: "Kleinbuchstaben", fr: "minuscules", tr: "küçük harf", tw: "小寫", ko: "소문자", uk: "малі"),
        Case::Upper => t!("ПРОПИСНЫЕ", "UPPERCASE", ja: "大文字", pt: "MAIÚSCULAS", zh: "大写", es: "MAYÚSCULAS", de: "Großbuchstaben", fr: "majuscules", tr: "BÜYÜK HARF", tw: "大寫", ko: "대문자", uk: "ВЕЛИКІ"),
        Case::Title => t!("Каждое Слово", "Title Case", ja: "各単語の先頭", pt: "Cada Palavra", zh: "每词首字母", es: "Cada Palabra", de: "Jedes Wort", fr: "Chaque Mot", tr: "Her Kelime", tw: "每詞首字母", ko: "각 단어 첫 글자", uk: "Кожне Слово"),
    };
    format!("{}: {value}", t!("Регистр", "Case", ja: "大文字/小文字", pt: "Maiúsculas/minúsculas", zh: "大小写", es: "Mayúsculas/minúsculas", de: "Groß-/Kleinschreibung", fr: "Casse", tr: "Büyük/küçük harf", tw: "大小寫", ko: "대/소문자", uk: "Регістр"))
}

pub(super) fn number_text(on: bool) -> String {
    let value = if on { t!("вкл", "on", ja: "オン", pt: "ligado", zh: "开", es: "activado", de: "an", fr: "activé", tr: "açık", tw: "開", ko: "켬", uk: "увімк.") }
        else { t!("выкл", "off", ja: "オフ", pt: "desligado", zh: "关", es: "desactivado", de: "aus", fr: "désactivé", tr: "kapalı", tw: "關", ko: "끔", uk: "вимк.") };
    format!("{}: {value}", t!("Нумерация", "Numbering", ja: "番号", pt: "Numeração", zh: "编号", es: "Numeración", de: "Nummerierung", fr: "Numérotation", tr: "Numaralandırma", tw: "編號", ko: "번호", uk: "Нумерація"))
}

pub(super) fn problem_text(p: &Problem) -> String {
    match p {
        Problem::Bad { old, new } => tf!("«{}» нельзя переименовать в «{}»", "\"{}\" can't be renamed to \"{}\"", ja: "「{}」を「{}」に変更することはできません", pt: "\"{}\" não pode ser renomeado para \"{}\"", zh: "无法将“{}”重命名为“{}”", es: "No se puede cambiar el nombre de \"{}\" a \"{}\"", de: "\"{}\" kann nicht in \"{}\" umbenannt werden", fr: "Impossible de renommer « {} » en « {} »", tr: "\"{}\" adı \"{}\" olarak değiştirilemez", tw: "無法將「{}」重新命名為「{}」", ko: "\"{}\"의 이름을 \"{}\"(으)로 바꿀 수 없습니다", uk: "«{}» не можна перейменувати на «{}»", old, new),
        Problem::Twice(name) => tf!("Одинаковое имя у нескольких объектов: {}", "Several items would get the same name: {}", ja: "複数の項目が同じ名前になります: {}", pt: "Vários itens ficariam com o mesmo nome: {}", zh: "多个项目将使用相同的名称：{}", es: "Varios elementos tendrían el mismo nombre: {}", de: "Mehrere Elemente bekämen denselben Namen: {}", fr: "Plusieurs éléments auraient le même nom : {}", tr: "Birden çok öğe aynı adı alırdı: {}", tw: "多個項目會使用相同的名稱：{}", ko: "여러 항목의 이름이 같아집니다: {}", uk: "Кілька елементів матимуть однакове ім'я: {}", name),
        Problem::Taken(name) => already_exists_text(Path::new(name)),
        Problem::Nested(name) => tf!("Папка, в которой лежит этот объект, тоже переименовывается: {}", "The folder of this item is being renamed too: {}", ja: "この項目のフォルダーも名前が変更されます: {}", pt: "A pasta deste item também está sendo renomeada: {}", zh: "此项目所在的文件夹也将被重命名：{}", es: "También se cambia el nombre de la carpeta de este elemento: {}", de: "Der Ordner dieses Elements wird ebenfalls umbenannt: {}", fr: "Le dossier de cet élément est aussi renommé : {}", tr: "Bu öğenin klasörü de yeniden adlandırılıyor: {}", tw: "此項目所在的資料夾也會重新命名：{}", ko: "이 항목이 있는 폴더의 이름도 바뀝니다: {}", uk: "Тека цього елемента теж перейменовується: {}", name),
    }
}

