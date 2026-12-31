//! Installed fonts (batch 2), at the end of the Personalization page: a real
//! read-only list from the Fonts registry keys — machine fonts under HKLM and
//! per-user fonts under HKCU, both
//! `SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts`, where each value name
//! is a font face (often several joined with " & ", usually with a
//! "(TrueType)"-style suffix) and the data is its file. Installing and
//! removing fonts stays in Windows Settings (`ms-settings:fonts`), as a
//! labelled jump; this section never writes the registry.

use super::*;

const MACHINE: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";
const USER: &str = r"HKCU\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";

/// One installed font face and where it is registered.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Font {
    pub(crate) name: String,
    pub(crate) machine: bool,
    pub(crate) user: bool,
}

/// A registry value name without its format suffix: "Arial (TrueType)" ->
/// "Arial", "MS Serif 8,10 (VGA res)" -> "MS Serif 8,10". A parenthetical
/// that is part of the name itself is kept.
pub(crate) fn family_name(raw: &str) -> String {
    let mut name = raw.trim();
    while let Some(open) = name.rfind('(').filter(|_| name.ends_with(')')) {
        let suffix = name[open + 1..name.len() - 1].trim().to_ascii_lowercase();
        if !matches!(suffix.as_str(), "truetype" | "opentype" | "type 1") && !suffix.ends_with(" res") {
            break;
        }
        name = name[..open].trim_end();
    }
    name.to_string()
}

/// The machine and user value names merged into one sorted list: " & "-joined
/// faces split apart, format suffixes stripped, duplicates (in any case, from
/// either key) folded into one entry that remembers both registrations.
pub(crate) fn merge(machine: &[String], user: &[String]) -> Vec<Font> {
    let mut fonts: Vec<Font> = vec![];
    let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (names, is_user) in [(machine, false), (user, true)] {
        for raw in names {
            for part in raw.split(" & ") {
                let name = family_name(part);
                if name.is_empty() {
                    continue;
                }
                match at.get(&name.to_lowercase()) {
                    Some(&i) => {
                        if is_user { fonts[i].user = true } else { fonts[i].machine = true }
                    }
                    None => {
                        at.insert(name.to_lowercase(), fonts.len());
                        fonts.push(Font { name, machine: !is_user, user: is_user });
                    }
                }
            }
        }
    }
    fonts.sort_by_cached_key(|f| f.name.to_lowercase());
    fonts
}

/// The installed fonts as registered right now (empty when neither key can be
/// read or holds anything).
fn installed() -> Vec<Font> {
    let names = |key: &str| winrust_common::reg::values(key).into_iter().map(|(name, _, _)| name).collect::<Vec<_>>();
    merge(&names(MACHINE), &names(USER))
}

fn scope(font: &Font) -> String {
    match (font.machine, font.user) {
        (true, true) => t!("системный и пользовательский", "system and user", zh: "系统和用户", tw: "系統和使用者", uk: "системний і користувацький", es: "del sistema y del usuario", de: "System und Benutzer", fr: "système et utilisateur", tr: "sistem ve kullanıcı").into(),
        (false, true) => t!("пользовательский", "user", zh: "用户字体", tw: "使用者字型", uk: "користувацький", es: "del usuario", de: "Benutzer", fr: "utilisateur", tr: "kullanıcı").into(),
        _ => t!("системный", "system", zh: "系统字体", tw: "系統字型", uk: "системний", es: "del sistema", de: "System", fr: "système", tr: "sistem").into(),
    }
}

pub(crate) fn rows() -> Vec<Row> {
    let fonts = installed();
    let mut rows = vec![Row::Header(t!("Шрифты", "Fonts", zh: "字体", tw: "字型", uk: "Шрифти", es: "Fuentes", de: "Schriftarten", fr: "Polices", tr: "Yazı tipleri").into())];
    if fonts.is_empty() {
        rows.push(Row::Info(
            t!("Установленные шрифты", "Installed fonts", zh: "已安装字体", tw: "已安裝字型", uk: "Встановлені шрифти", es: "Fuentes instaladas", de: "Installierte Schriftarten", fr: "Polices installées", tr: "Yüklü yazı tipleri").into(),
            t!("не удалось прочитать список", "the list could not be read", zh: "未能读到列表（注册表为空或无法读取）", tw: "未能讀到清單（登錄為空或無法讀取）", uk: "не вдалося прочитати список", es: "no se pudo leer la lista", de: "Liste konnte nicht gelesen werden", fr: "liste illisible", tr: "liste okunamadı").into(),
        ));
    } else {
        let count = fonts.len();
        rows.push(Row::Info(
            t!("Установленные шрифты", "Installed fonts", zh: "已安装字体", tw: "已安裝字型", uk: "Встановлені шрифти", es: "Fuentes instaladas", de: "Installierte Schriftarten", fr: "Polices installées", tr: "Yüklü yazı tipleri").into(),
            tf!("{} шрифтов", "{} fonts", zh: "共 {} 个", tw: "共 {} 個", uk: "{} шрифтів", es: "{} fuentes", de: "{} Schriftarten", fr: "{} polices", tr: "{} yazı tipi", count),
        ));
    }
    rows.push(Row::Hint(
        Box::new(Row::Item(
            t!("Установить или удалить шрифт в параметрах Windows…", "Install or remove a font in Windows Settings…", zh: "在 Windows 设置中安装或卸载字体…", tw: "在 Windows 設定中安裝或解除安裝字型…", uk: "Встановити або видалити шрифт у параметрах Windows…", es: "Instalar o quitar una fuente en Configuración de Windows…", de: "Schriftart in den Windows-Einstellungen installieren oder entfernen …", fr: "Installer ou supprimer une police dans les paramètres Windows…", tr: "Windows Ayarları'nda yazı tipi yükle veya kaldır…").into(),
            t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中", uk: "у параметрах Windows", es: "en Configuración de Windows", de: "in den Windows-Einstellungen", fr: "dans les paramètres Windows", tr: "Windows Ayarları'nda").into(),
            Cmd::NativeSettings("ms-settings:fonts"),
        )),
        t!("Здесь только список установленных шрифтов; установка и удаление — в параметрах Windows (переход)", "This is only the list of installed fonts; installing and removing happens in Windows Settings (a jump there)", zh: "这里只读显示已装字体列表；安装和卸载在 Windows 设置中完成（跳转过去）", tw: "這裡只讀顯示已安裝字型清單；安裝和解除安裝在 Windows 設定中完成（跳轉過去）", uk: "Тут лише список встановлених шрифтів; встановлення та видалення — у параметрах Windows (перехід)", es: "Aquí solo está la lista de fuentes instaladas; instalar y quitar se hace en Configuración de Windows (salto allí)", de: "Hier steht nur die Liste installierter Schriftarten; Installieren und Entfernen geschieht in den Windows-Einstellungen (Sprung dorthin)", fr: "Ici, seule la liste des polices installées ; l’installation et la suppression se font dans les paramètres Windows (saut là-bas)", tr: "Burada yalnızca yüklü yazı tiplerinin listesi var; yükleme ve kaldırma Windows Ayarları'nda yapılır (oraya geçiş)").into(),
    ));
    rows.extend(fonts.iter().map(|f| Row::Info(f.name.clone(), scope(f))));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn strips_format_suffixes_but_keeps_name_parentheticals() {
        assert_eq!(family_name("Arial (TrueType)"), "Arial");
        assert_eq!(family_name("Segoe UI Variable (OpenType)"), "Segoe UI Variable");
        assert_eq!(family_name("MS Serif 8,10,12 (VGA res)"), "MS Serif 8,10,12");
        assert_eq!(family_name("Fixedsys (All res)"), "Fixedsys");
        assert_eq!(family_name("Foo (Bar)"), "Foo (Bar)");
        assert_eq!(family_name("  Consolas  "), "Consolas");
        assert_eq!(family_name("(TrueType)"), "");
    }

    #[test]
    fn merges_dedupes_and_sorts_machine_and_user_fonts() {
        let fonts = merge(
            &names(&["Consolas (TrueType)", "Arial Bold & Arial Bold Italic (TrueType)", "arial (TrueType)"]),
            &names(&["Arial (TrueType)", "My Font (TrueType)", ""]),
        );
        assert_eq!(fonts, [
            Font { name: "arial".into(), machine: true, user: true },
            Font { name: "Arial Bold".into(), machine: true, user: false },
            Font { name: "Arial Bold Italic".into(), machine: true, user: false },
            Font { name: "Consolas".into(), machine: true, user: false },
            Font { name: "My Font".into(), machine: false, user: true },
        ]);
    }

    #[test]
    fn empty_registries_give_an_empty_list() {
        assert!(merge(&[], &[]).is_empty());
        assert!(merge(&names(&["", " (TrueType)"]), &[]).is_empty());
    }
}
