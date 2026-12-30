//! Storage Sense details (batch 2): run cadence, temporary-files cleanup, and the
//! Recycle Bin / Downloads retention, next to the main switch on the Power & storage
//! page. The values live under HKCU ...\StorageSense\Parameters\StoragePolicy with
//! numeric names (verified against several independent write-ups, 2026-12-30):
//! "01" main switch, "2048" cadence in days (0 = during low free disk space),
//! "04" delete temporary files, "08"+"256" Recycle Bin on/off + retention days,
//! "32"+"512" Downloads on/off + retention days. A refused write is reported by
//! the caller, never shown as saved; every write is read back.

use super::*;

// Op::SysOpt ids: 29 cadence picker, 30 Recycle Bin retention, 31 Downloads retention.
pub(crate) const CADENCE_ID: u8 = 29;
pub(crate) const RECYCLE_ID: u8 = 30;
pub(crate) const DOWNLOADS_ID: u8 = 31;

/// Cadence values Windows offers for "2048", in picker order.
const CADENCE: [u32; 4] = [0, 1, 7, 30];
/// Retention values Windows offers for "256"/"512", in picker order (0 = never).
const RETENTION: [u32; 5] = [0, 1, 14, 30, 60];

fn policy(name: &str) -> Option<u32> {
    sys::dword(HKEY_CURRENT_USER, STORAGE_SENSE, name)
}

/// Picker index of a cadence value; missing or unknown means "during low free
/// disk space", the Windows default.
pub(crate) fn cadence_index(value: Option<u32>) -> usize {
    value.and_then(|v| CADENCE.iter().position(|&c| c == v)).unwrap_or(0)
}

/// Effective retention in days (0 = never) from the on/off and days values.
/// With neither value written Windows uses `default_days` (30 for the Recycle
/// Bin, 0 for Downloads); an explicit off or 0 days always means never.
pub(crate) fn retention_days(enable: Option<u32>, days: Option<u32>, default_days: u32) -> u32 {
    match (enable, days) {
        (Some(0), _) | (_, Some(0)) => 0,
        (_, Some(d)) => d,
        _ => default_days,
    }
}

/// Picker index of a retention value; None for a value Windows does not offer
/// (shown as-is in the row, never silently rounded to an offered one).
pub(crate) fn retention_index(days: u32) -> Option<usize> {
    RETENTION.iter().position(|&d| d == days)
}

fn cadence_labels() -> Vec<String> {
    vec![
        t!("При нехватке места на диске", "During low free disk space", zh: "磁盘空间不足时", tw: "磁碟空間不足時", uk: "За нестачі місця на диску").into(),
        t!("Каждый день", "Every day", zh: "每天", tw: "每天", uk: "Щодня").into(),
        t!("Каждую неделю", "Every week", zh: "每周", tw: "每週", uk: "Щотижня").into(),
        t!("Каждый месяц", "Every month", zh: "每月", tw: "每月", uk: "Щомісяця").into(),
    ]
}

fn retention_label(days: u32) -> String {
    match days {
        0 => t!("Никогда", "Never", zh: "从不", tw: "永不", uk: "Ніколи").into(),
        1 => t!("1 день", "1 day", zh: "1 天", tw: "1 天", uk: "1 день").into(),
        d => tf!("{d} дней", "{d} days", zh: "{d} 天", tw: "{d} 天", uk: "{d} днів"),
    }
}

fn retention_labels() -> Vec<String> {
    RETENTION.iter().map(|&d| retention_label(d)).collect()
}

fn cadence_text() -> String {
    cadence_labels()[cadence_index(policy("2048"))].clone()
}
fn recycle_days() -> u32 {
    retention_days(policy("08"), policy("256"), 30)
}
fn downloads_days() -> u32 {
    retention_days(policy("32"), policy("512"), 0)
}
fn recycle_text() -> String {
    retention_label(recycle_days())
}
fn downloads_text() -> String {
    retention_label(downloads_days())
}

pub(crate) fn choices(id: u8) -> (Vec<String>, Option<usize>) {
    match id {
        CADENCE_ID => (cadence_labels(), Some(cadence_index(policy("2048")))),
        RECYCLE_ID => (retention_labels(), retention_index(recycle_days())),
        _ => (retention_labels(), retention_index(downloads_days())),
    }
}

/// Writes picker entry `i` and reads it back; false when Windows refused.
pub(crate) fn apply(id: u8, i: usize) -> bool {
    match id {
        CADENCE_ID => {
            let Some(&days) = CADENCE.get(i) else { return false };
            sys::set_hkcu_dword(STORAGE_SENSE, "2048", days) && policy("2048") == Some(days)
        }
        RECYCLE_ID | DOWNLOADS_ID => {
            let Some(&days) = RETENTION.get(i) else { return false };
            let (enable, name) = if id == RECYCLE_ID { ("08", "256") } else { ("32", "512") };
            let on = u32::from(days > 0);
            sys::set_hkcu_dword(STORAGE_SENSE, name, days)
                && sys::set_hkcu_dword(STORAGE_SENSE, enable, on)
                && policy(name) == Some(days)
                && policy(enable) == Some(on)
        }
        _ => false,
    }
}

/// The Storage Sense detail rows, under its main switch.
pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row::Cycle(
            t!("Запускать контроль памяти", "Run Storage Sense", zh: "运行存储感知", tw: "執行儲存空間感知器", uk: "Запускати контроль пам'яті").into(),
            cadence_text, Op::SysOpt(CADENCE_ID),
        ),
        Row::Toggle {
            label: t!("Удалять временные файлы, которые не используют приложения", "Delete temporary files that my apps aren't using", zh: "删除应用未使用的临时文件", tw: "刪除應用程式未使用的暫存檔案", uk: "Видаляти тимчасові файли, які не використовують програми").into(),
            key: STORAGE_SENSE, name: "04", on_when: 1, default: 1,
        },
        Row::Cycle(
            t!("Удалять из корзины файлы, лежащие дольше", "Delete files in the Recycle Bin if they have been there for over", zh: "删除回收站中超过此时长的文件", tw: "刪除資源回收筒中超過此時間的檔案", uk: "Видаляти з кошика файли, що лежать довше").into(),
            recycle_text, Op::SysOpt(RECYCLE_ID),
        ),
        Row::Hint(
            Box::new(Row::Cycle(
                t!("Удалять из папки загрузок файлы, не открывавшиеся дольше", "Delete files in the Downloads folder if they haven't been opened for more than", zh: "删除下载文件夹中超过此时长未打开的文件", tw: "刪除下載資料夾中超過此時間未開啟的檔案", uk: "Видаляти з папки завантажень файли, які не відкривалися довше").into(),
                downloads_text, Op::SysOpt(DOWNLOADS_ID),
            )),
            t!("Такие файлы удаляются навсегда; «Никогда» сохраняет их все", "Such files are deleted for good; Never keeps them all", zh: "这类文件会被永久删除；选“从不”则全部保留", tw: "這類檔案會被永久刪除；選「永不」則全部保留", uk: "Такі файли видаляються назавжди; «Ніколи» зберігає їх усі").into(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cadence_values_map_to_the_picker() {
        assert_eq!(cadence_index(None), 0);
        assert_eq!(cadence_index(Some(0)), 0);
        assert_eq!(cadence_index(Some(1)), 1);
        assert_eq!(cadence_index(Some(7)), 2);
        assert_eq!(cadence_index(Some(30)), 3);
        assert_eq!(cadence_index(Some(14)), 0, "unknown cadence falls back to the default");
        assert_eq!(cadence_labels().len(), CADENCE.len());
    }

    #[test]
    fn retention_defaults_and_off_meanings() {
        // nothing written: Recycle Bin defaults to 30 days, Downloads to never
        assert_eq!(retention_days(None, None, 30), 30);
        assert_eq!(retention_days(None, None, 0), 0);
        // an explicit off or 0 days always means never
        assert_eq!(retention_days(Some(0), Some(30), 30), 0);
        assert_eq!(retention_days(Some(1), Some(0), 30), 0);
        assert_eq!(retention_days(Some(1), Some(14), 30), 14);
        assert_eq!(retention_days(None, Some(60), 0), 60);
        assert_eq!(retention_days(Some(1), None, 30), 30);
    }

    #[test]
    fn retention_picker_covers_the_offered_values() {
        for (i, &d) in RETENTION.iter().enumerate() {
            assert_eq!(retention_index(d), Some(i));
        }
        assert_eq!(retention_index(7), None, "unoffered values are shown as-is");
        assert_eq!(retention_labels().len(), RETENTION.len());
        assert_ne!(retention_label(0), retention_label(1));
    }

    #[test]
    fn detail_rows_have_all_four_controls() {
        let rows = rows();
        assert_eq!(rows.len(), 4);
        assert!(matches!(rows[0], Row::Cycle(_, _, Op::SysOpt(CADENCE_ID))));
        assert!(matches!(&rows[1], Row::Toggle { name: "04", on_when: 1, default: 1, .. }));
        assert!(matches!(rows[2], Row::Cycle(_, _, Op::SysOpt(RECYCLE_ID))));
        assert!(matches!(&rows[3], Row::Hint(inner, _) if matches!(**inner, Row::Cycle(_, _, Op::SysOpt(DOWNLOADS_ID)))));
        assert_eq!(choices(CADENCE_ID).0.len(), CADENCE.len());
        assert_eq!(choices(RECYCLE_ID).0.len(), RETENTION.len());
        assert_eq!(choices(DOWNLOADS_ID).0.len(), RETENTION.len());
        assert!(!apply(99, 0));
        assert!(!apply(CADENCE_ID, CADENCE.len()));
        assert!(!apply(RECYCLE_ID, RETENTION.len()));
    }
}
