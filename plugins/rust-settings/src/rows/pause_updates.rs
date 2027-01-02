//! Pause Windows Update (batch 2), on the Windows Update page. This is the
//! same pause Windows' own Settings offers (at most 5 weeks, no longer):
//! six ISO 8601 UTC string values under HKLM
//! SOFTWARE\Microsoft\WindowsUpdate\UX\Settings — PauseUpdatesStartTime /
//! PauseUpdatesExpiryTime plus the feature/quality start/end pairs.
//! Resuming deletes all six. The values live in HKLM, so a pick asks for
//! administrator rights by default (one UAC prompt into this exe again,
//! `--pause-updates <weeks>`, like `--sec`/`--net`) and the result is read
//! back before it is shown as done; a cancelled prompt or a refused write
//! is said out loud, never faked. While paused, Windows downloads and
//! installs nothing, security updates included, until the expiry.

use super::*;

// Op::SysOpt id: 34 pause-updates picker (see system_opts.rs).
pub(crate) const PAUSE_ID: u8 = 34;

const KEY: &str = r"SOFTWARE\Microsoft\WindowsUpdate\UX\Settings";
const STARTS: [&str; 3] = ["PauseUpdatesStartTime", "PauseFeatureUpdatesStartTime", "PauseQualityUpdatesStartTime"];
const ENDS: [&str; 3] = ["PauseUpdatesExpiryTime", "PauseFeatureUpdatesEndTime", "PauseQualityUpdatesEndTime"];
const DAY: i64 = 86_400;

// --- pure UTC date logic (no new dependency) ---

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9).rem_euclid(12);
    era * 146_097 + (yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + d - 1) - 719_468
}

/// The civil date (year, month, day) of a day count since 1970-01-01.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29, // February, leap year
        _ => 28,
    }
}

/// Epoch seconds as the ISO 8601 UTC text Windows writes: `2027-01-07T12:00:00Z`.
pub(crate) fn format_iso(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(DAY), secs.rem_euclid(DAY));
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Strict inverse of `format_iso`; anything else (bad separators, a missing
/// `Z`, February 30th, hour 24) is None, never a guessed date.
pub(crate) fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'Z' {
        return None;
    }
    let num = |at: usize, n: usize| -> Option<i64> {
        b[at..at + n].iter().try_fold(0i64, |v, c| c.is_ascii_digit().then_some(v * 10 + i64::from(c - b'0')))
    };
    let (y, m, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (hh, mm, ss) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) || hh > 23 || mm > 59 || ss > 59 {
        return None;
    }
    Some(days_from_civil(y, m, d) * DAY + hh * 3600 + mm * 60 + ss)
}

/// The (start, expiry) texts for pausing `weeks` (1..=5, the native limit)
/// from `now`; None outside that range — no over-limit hack.
pub(crate) fn pause_window(now: i64, weeks: u8) -> Option<(String, String)> {
    (1..=5).contains(&weeks).then(|| (format_iso(now), format_iso(now + i64::from(weeks) * 7 * DAY)))
}

/// A live pause from the stored expiry text: (expiry epoch seconds, whole
/// days left, rounded up). Missing, unreadable or already expired counts
/// as not paused, as Windows itself treats it.
pub(crate) fn paused_until(expiry: Option<&str>, now: i64) -> Option<(i64, i64)> {
    let end = parse_iso(expiry?)?;
    (end > now).then_some((end, (end - now + DAY - 1) / DAY))
}

/// Picker entry for a live pause: the weeks still to run, rounded up and
/// clamped to the offered 1..=5 (a longer stored pause shows as 5).
pub(crate) fn picker_index(days_left: i64) -> usize {
    ((days_left + 6) / 7).clamp(1, 5) as usize
}

// --- registry state ---

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn value(name: &str) -> Option<String> {
    sys::string(HKEY_LOCAL_MACHINE, KEY, name)
}

/// The live pause as stored right now, read fresh on every draw.
fn live_pause() -> Option<(i64, i64)> {
    paused_until(value(ENDS[0]).as_deref(), now_secs())
}

/// Writes the six values (weeks 1..=5) or deletes them all (weeks 0) and
/// reads them back; true only when the registry really holds the result.
/// Every value is attempted even when one is refused.
fn write(weeks: u8) -> bool {
    if weeks == 0 {
        let deleted = STARTS.iter().chain(&ENDS).fold(true, |ok, name| sys::delete_hklm_value(KEY, name) && ok);
        return deleted && STARTS.iter().chain(&ENDS).all(|name| value(name).is_none());
    }
    let Some((start, end)) = pause_window(now_secs(), weeks) else { return false };
    let written = STARTS.iter().fold(true, |ok, name| sys::set_hklm_string(KEY, name, &start) && ok)
        & ENDS.iter().fold(true, |ok, name| sys::set_hklm_string(KEY, name, &end) && ok);
    written && STARTS.iter().all(|name| value(name).as_deref() == Some(&start)) && ENDS.iter().all(|name| value(name).as_deref() == Some(&end))
}

/// The read-back shape of a pause, pure for tests: all three starts one
/// parseable time, all three ends one parseable time exactly `weeks`
/// later and still ahead, the start not in the future. Anything less —
/// a value policy put back, a half-written set — is not verified.
/// Weeks 0 verifies only when all six values are really gone.
pub(crate) fn verified_shape(starts: &[Option<String>], ends: &[Option<String>], weeks: u8, now: i64) -> bool {
    if weeks == 0 {
        return starts.iter().chain(ends).all(|v| v.is_none());
    }
    if starts.len() != 3 || ends.len() != 3 {
        return false;
    }
    let one = |vs: &[Option<String>]| -> Option<i64> {
        let first = vs[0].as_deref()?;
        vs.iter().all(|v| v.as_deref() == Some(first)).then(|| parse_iso(first)).flatten()
    };
    match (one(starts), one(ends)) {
        (Some(start), Some(end)) => {
            end - start == i64::from(weeks) * 7 * DAY && end > now && start <= now + 60
        }
        _ => false,
    }
}

/// Whether the six stored values form one consistent pause window at
/// all (an expired one included); a partial or garbled set is not the
/// same as "not paused" and is shown as incomplete.
pub(crate) fn consistent_shape(starts: &[Option<String>], ends: &[Option<String>]) -> bool {
    if starts.iter().chain(ends).all(|v| v.is_none()) {
        return true; // cleanly resumed
    }
    let one = |vs: &[Option<String>]| -> Option<i64> {
        let first = vs.first()?.as_deref()?;
        vs.iter().all(|v| v.as_deref() == Some(first)).then(|| parse_iso(first)).flatten()
    };
    matches!((one(starts), one(ends)), (Some(start), Some(end)) if end > start)
}

fn stored_shape() -> (Vec<Option<String>>, Vec<Option<String>>) {
    (STARTS.iter().map(|name| value(name)).collect(), ENDS.iter().map(|name| value(name)).collect())
}

/// Read-back check after the elevated helper ran (it picked its own start
/// time, so this checks the shape, not the exact texts).
fn verified(weeks: u8) -> bool {
    let (starts, ends) = stored_shape();
    verified_shape(&starts, &ends, weeks, now_secs())
}

/// Entry point for the elevated helper: `rust-settings.exe --pause-updates
/// <0..=5>` (a trailing `--sid …` from elevate.rs is ignored). Exit code:
/// 0 done and read back, 1 refused/failed, 2 invalid arguments.
pub(crate) fn run_cli(args: &[String]) -> i32 {
    let Some(weeks) = args.first().and_then(|a| a.parse::<u8>().ok()).filter(|w| *w <= 5) else { return 2 };
    i32::from(!write(weeks))
}

// --- picker row ---

fn labels() -> Vec<String> {
    vec![
        t!("Не приостанавливать", "Not paused", zh: "不暂停", tw: "不暫停", uk: "Не призупиняти").into(),
        t!("1 неделя", "1 week", zh: "1 周", tw: "1 週", uk: "1 тиждень").into(),
        t!("2 недели", "2 weeks", zh: "2 周", tw: "2 週", uk: "2 тижні").into(),
        t!("3 недели", "3 weeks", zh: "3 周", tw: "3 週", uk: "3 тижні").into(),
        t!("4 недели", "4 weeks", zh: "4 周", tw: "4 週", uk: "4 тижні").into(),
        t!("5 недель", "5 weeks", zh: "5 周", tw: "5 週", uk: "5 тижнів").into(),
    ]
}

pub(crate) fn choices() -> (Vec<String>, Option<usize>) {
    let cur = live_pause().map_or(0, |(_, days)| picker_index(days));
    (labels(), Some(cur))
}

/// The value shown on the row: the real stored state, expiry date included.
fn text() -> String {
    let (starts, ends) = stored_shape();
    if !consistent_shape(&starts, &ends) {
        return t!("значения паузы неполные — выберите срок заново", "pause values incomplete — pick a duration again", zh: "暂停更新的值不完整 — 请重新选择时长", tw: "暫停更新的值不完整 — 請重新選擇時長", uk: "значення паузи неповні — виберіть строк ще раз").into();
    }
    match live_pause() {
        None => labels()[0].clone(),
        Some((end, days)) => {
            let date = &format_iso(end)[..10];
            tf!("приостановлено до {date} (UTC, осталось дн.: {days})", "paused until {date} (UTC, {days} days left)", zh: "已暂停到 {date}（UTC，还剩 {days} 天）", tw: "已暫停到 {date}（UTC，還剩 {days} 天）", uk: "призупинено до {date} (UTC, лишилося дн.: {days})")
        }
    }
}

fn failed() -> String {
    t!("Не удалось изменить паузу обновлений: нужны права администратора.", "Could not change the update pause: administrator rights are needed.", zh: "暂停更新修改失败：需要管理员权限。", tw: "暫停更新修改失敗：需要系統管理員權限。", uk: "Не вдалося змінити паузу оновлень: потрібні права адміністратора.").into()
}

/// Applies picker entry `i` (0 = resume, 1..=5 = pause that many weeks);
/// Some(message) when it did not happen. Asks for administrator rights by
/// default (one UAC prompt) unless already elevated.
pub(crate) fn apply(i: usize) -> Option<String> {
    let Ok(weeks) = u8::try_from(i) else { return Some(failed()) };
    if weeks > 5 {
        return Some(failed());
    }
    if weeks == 0 && STARTS.iter().chain(&ENDS).all(|name| value(name).is_none()) {
        return None; // already resumed: no prompt for a no-op
    }
    if winrust_common::proc::elevated() {
        return (!write(weeks)).then(failed);
    }
    let Some(exe) = std::env::current_exe().ok() else { return Some(failed()) };
    let weeks_text = weeks.to_string();
    match super::elevate::execute(&exe, &["--pause-updates", &weeks_text], false) {
        super::elevate::Outcome::Done(0) if verified(weeks) => None,
        super::elevate::Outcome::Cancelled => Some(
            t!("Запрос прав администратора отменён, пауза обновлений не изменена; выберите ещё раз, чтобы запросить снова.", "Administrator prompt cancelled, the update pause was not changed; pick again to request rights again.", zh: "已取消管理员确认，暂停更新没有修改；再选一次会重新请求权限。", tw: "已取消系統管理員確認，暫停更新沒有修改；再選一次會重新請求權限。", uk: "Запит прав адміністратора скасовано, паузу оновлень не змінено; виберіть ще раз, щоб запитати знову.").into(),
        ),
        super::elevate::Outcome::LaunchFailed(code) => Some(tf!("没启动起来：Windows 拒绝启动辅助程序（错误 {}），暂停更新没有修改", "Never started: Windows refused to launch the helper (error {}), the update pause was not changed", zh: "没启动起来：Windows 拒绝启动辅助程序（错误 {}），暂停更新没有修改", tw: "沒啟動起來：Windows 拒絕啟動輔助程式（錯誤 {}），暫停更新沒有修改", uk: "Не запустилося: Windows відмовила в запуску помічника (помилка {}), паузу оновлень не змінено", code)),
        super::elevate::Outcome::TimedOut => Some(t!("等了 10 分钟辅助程序还没结束，可能还在后台运行，结果不确定；稍后看暂停状态，不要重复选", "The helper did not finish within 10 minutes and may still be running in the background; the result is uncertain, check the pause state later instead of picking again", zh: "等了 10 分钟辅助程序还没结束，可能还在后台运行，结果不确定；稍后看暂停状态，不要重复选", tw: "等了 10 分鐘輔助程式還沒結束，可能還在背景執行，結果不確定；稍後看暫停狀態，不要重複選", uk: "Помічник не завершився за 10 хвилин і може ще працювати у фоні; результат непевний, перевірте стан паузи пізніше, а не вибирайте знову").into()),
        _ => Some(failed()),
    }
}

/// The pause row for the Windows Update page, with its limits said plainly.
pub(crate) fn row() -> Row {
    Row::Hint(
        Box::new(Row::Cycle(
            t!("Приостановить обновления", "Pause updates", zh: "暂停更新", tw: "暫停更新", uk: "Призупинити оновлення").into(),
            text, Op::SysOpt(PAUSE_ID),
        )),
        t!("Пока пауза действует, Windows не скачивает и не устанавливает обновления, включая обновления безопасности; по истечении срока всё возобновится само. Максимум 5 недель, как в самих параметрах Windows. Изменение требует прав администратора: после выбора появится один системный запрос.", "While paused, Windows downloads and installs no updates, security updates included; they resume on their own when the pause ends. At most 5 weeks, as in Windows Settings itself. Changing this needs administrator rights: one system prompt appears after you pick.", zh: "暂停期间 Windows 不会下载或安装更新，包括安全更新；到期后自动恢复。最长 5 周，和 Windows 原生设置一致。修改需要管理员权限，选完会弹一次系统确认。", tw: "暫停期間 Windows 不會下載或安裝更新，包括安全性更新；到期後自動恢復。最長 5 週，與 Windows 原生設定一致。修改需要系統管理員權限，選完會彈一次系統確認。", uk: "Поки діє пауза, Windows не завантажує й не встановлює оновлення, включно з оновленнями безпеки; після завершення все відновиться само. Найбільше 5 тижнів, як у самих параметрах Windows. Зміна потребує прав адміністратора: після вибору з'явиться один системний запит.").into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_windows_run_one_and_five_weeks() {
        let now = parse_iso("2026-12-31T12:00:00Z").unwrap();
        assert_eq!(pause_window(now, 1), Some(("2026-12-31T12:00:00Z".into(), "2027-01-07T12:00:00Z".into())));
        assert_eq!(pause_window(now, 5).unwrap().1, "2027-02-04T12:00:00Z");
        assert_eq!(pause_window(now, 0), None);
        assert_eq!(pause_window(now, 6), None, "past the native 5-week limit");
        // month-end and leap-year carries
        let jan31 = parse_iso("2026-01-31T00:00:00Z").unwrap();
        assert_eq!(pause_window(jan31, 1).unwrap().1, "2026-02-07T00:00:00Z");
        let feb28 = parse_iso("2024-02-28T23:59:59Z").unwrap();
        assert_eq!(pause_window(feb28, 1).unwrap().1, "2024-03-06T23:59:59Z");
    }

    #[test]
    fn iso_text_round_trips_and_rejects_nonsense() {
        for s in ["1970-01-01T00:00:00Z", "2024-02-29T12:34:56Z", "2026-12-31T23:59:59Z", "2100-03-01T00:00:01Z"] {
            assert_eq!(format_iso(parse_iso(s).unwrap()), s);
        }
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
        for bad in ["", "2026-12-31", "2026-12-31 12:00:00Z", "2026-12-31T12:00:00", "2026-13-01T00:00:00Z",
                    "2026-02-30T00:00:00Z", "2025-02-29T00:00:00Z", "2026-12-31T24:00:00Z", "2026-12-31T12:60:00Z",
                    "abcd-12-31T12:00:00Z", "1969-12-31T23:59:59Z"] {
            assert_eq!(parse_iso(bad), None, "{bad}");
        }
    }

    #[test]
    fn expiry_decides_paused_or_not() {
        let now = parse_iso("2026-12-31T12:00:00Z").unwrap();
        assert_eq!(paused_until(Some("2027-01-07T12:00:00Z"), now), Some((now + 7 * DAY, 7)));
        assert_eq!(paused_until(Some("2027-01-01T13:00:00Z"), now).unwrap().1, 2, "part days round up");
        assert_eq!(paused_until(Some("2026-12-31T12:00:00Z"), now), None, "expiring now is over");
        assert_eq!(paused_until(Some("2026-12-01T00:00:00Z"), now), None, "expired counts as not paused");
        assert_eq!(paused_until(Some("garbage"), now), None);
        assert_eq!(paused_until(None, now), None);
        assert_eq!(picker_index(1), 1);
        assert_eq!(picker_index(7), 1);
        assert_eq!(picker_index(8), 2);
        assert_eq!(picker_index(35), 5);
        assert_eq!(picker_index(365), 5, "a longer stored pause clamps to the offered maximum");
    }

    #[test]
    fn read_back_shape_must_be_exactly_the_pause_written() {
        let now = parse_iso("2026-12-31T12:00:00Z").unwrap();
        let (start, end) = pause_window(now, 2).unwrap();
        let starts = vec![Some(start.clone()); 3];
        let ends = vec![Some(end.clone()); 3];
        assert!(verified_shape(&starts, &ends, 2, now));
        assert!(!verified_shape(&starts, &ends, 1, now), "wrong duration is not the pick");
        assert!(!verified_shape(&starts, &ends, 2, now + 15 * DAY), "already over");
        let mut rolled = ends.clone();
        rolled[1] = Some(start.clone()); // policy put one end back
        assert!(!verified_shape(&starts, &rolled, 2, now));
        let mut missing = starts.clone();
        missing[2] = None;
        assert!(!verified_shape(&missing, &ends, 2, now), "half-written is unverified");
        assert!(verified_shape(&[None, None, None], &[None, None, None], 0, now));
        assert!(!verified_shape(&starts, &[None, None, None], 0, now), "resume must clear all six");
        assert!(consistent_shape(&starts, &ends));
        assert!(consistent_shape(&[None, None, None], &[None, None, None]));
        assert!(!consistent_shape(&missing, &ends), "partial set is incomplete, not unpaused");
        assert!(!consistent_shape(&[Some("garbage".into()), None, None], &[None, None, None]));
    }

    #[test]
    fn picker_offers_resume_plus_five_weeks_and_bad_args_write_nothing() {
        assert_eq!(choices().0.len(), 6);
        assert_eq!(labels().len(), 6);
        assert!(matches!(row(), Row::Hint(inner, _) if matches!(*inner, Row::Cycle(_, _, Op::SysOpt(PAUSE_ID)))));
        assert!(apply(6).is_some(), "past the picker: refused before any write");
        assert_eq!(run_cli(&[]), 2);
        assert_eq!(run_cli(&["6".into()]), 2);
        assert_eq!(run_cli(&["x".into()]), 2);
    }
}
