//! Shared UI row, command, action, prompt, theme, and geometry types for rust-settings.
use crate::{audio, bright, ext, live, menu, net, netops, overview, power, sidebar, wifi};
use windows_sys::Win32::Foundation::RECT;

pub(crate) enum Row {
    /// On when the DWORD equals `on_when`; a missing value counts as `default`.
    Toggle { label: String, key: &'static str, name: &'static str, on_when: u32, default: u32 },
    Info(String, String),
    /// A click does `Op`; the value shown is read live.
    Cycle(String, fn() -> String, Op),
    /// The volume of the speakers, the microphone or one app, or the display's brightness.
    Slider(String, Dial),
    /// A row that does `Cmd` on a click; the value is shown dim on the right.
    Item(String, String, Cmd),
    /// One of the four slots of the display-arrangement picture; every slot draws its own quarter of it.
    Arrange(u8),
    /// A network adapter; a click shows or hides its details (the Info rows after it) when `bool` is set.
    Adapter(net::Adapter, bool),
    /// A section title above a group of rows (not clickable).
    Header(String),
    /// A switch whose state is read live (None: no such device, drawn disabled); a click does `Op`.
    Switch(String, fn() -> Option<bool>, Op),
    /// A visible Wi-Fi network and its status text: a click connects (asking for a password when it has no profile),
    /// a right click disconnects or forgets a saved one.
    Wifi(wifi::Net, String),
    /// A non-clickable status row of the Default apps page: label, status text, colour (green check: done).
    State(String, String, Tone),
    /// A right-click menu extension: its switch blocks or unblocks the CLSID.
    Menu(menu::Entry),
    /// An optional Windows update (id, title, picked): its switch picks it for "Install selected".
    Optional(String, String, bool),
    /// One row of the style gallery; like `Arrange`, every row draws its part of a two-row line of cards.
    Styles(u8), Walls(Vec<live::Video>, u8), // Walls: a line of wallpaper thumbnails, in two rows like Styles
    /// The colour circles, over two rows.
    Swatches(u8),
    /// One of the four slots of the wallpaper's picture, drawn like `Arrange`.
    Preview(u8),
    /// Wraps a row with a muted second-line description inside `ROW_H`.
    Hint(Box<Row>, String),
    /// Topbar live preview (`kind`: 0 clock, 1 island, 2 bar, 3 buttons) or 4-card position picker.
    BarPreview(u8, u8), BarPosition(u8), PowerOrder, BarMenuItem(u8, bool, bool),
}

/// What a slider sets.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Dial {
    Sound(audio::Src),
    Bright,
}

pub(crate) fn sound_refused() -> String {
    t!("Звук не изменился: устройство отклонило изменение, ползунок вернулся к реальному уровню", "The sound did not change: the device refused, the slider is back at the real level", zh: "声音没改成：设备拒绝了这次更改，滑杆已回到实际音量", tw: "聲音沒改成：裝置拒絕了這次更改，滑桿已回到實際音量").into()
}
impl Dial {
    pub(crate) fn level(self) -> Option<f32> {
        match self { Dial::Sound(src) => audio::volume(src), Dial::Bright => bright::level() }
    }
    /// False when the device refused (sound, read back at once); brightness is async (bright.rs notes + restores).
    pub(crate) fn set(self, v: f32, note: fn(String)) -> bool {
        let landed = match self {
            Dial::Sound(src) => audio::set_volume(src, v),
            Dial::Bright => { bright::set(v, note); true }
        };
        if landed && self == Dial::Sound(audio::Src::Out) { overview::set_volume(v); } // never show a refused level
        landed
    }
}

/// A slider being dragged and the ends of its bar (device px).
pub(crate) struct Drag {
    pub(crate) dial: Dial,
    pub(crate) l: i32,
    pub(crate) r: i32,
    pub(crate) failed: bool, // a refused step was already noted this drag
}

/// How a `Row::State` shows its value: good (green with a check), needs setup (accent), or not installed / inactive (dim).
#[derive(Clone, Copy)]
pub(crate) enum Tone {
    Good,
    Todo,
    Off,
}

#[derive(Clone, Copy)]
pub(crate) enum Op {
    Res,
    Hz,
    Mute,
    MicMute,
    Orient,
    Scale,
    Hdr,
    Monitor,  // which display the rows below act on
    Topology, // extend / duplicate / one screen only
    Primary,  // make the selected display the main one
    BarHere,  // the topbar's taskbar on the selected display (not the main one)
    Screen,
    Sleep,
    Button { battery: bool, actions: power::ButtonActions },
    SaverAt, FastStartup, // SaverAt: the battery level at which Windows turns energy saver on; FastStartup: the HKLM HiberbootEnabled switch
    Plan,
    PowerMode,
    Radio,  // Wi-Fi on/off
    Hidden, // asks for the name of a hidden network
    Nop, // a live value that does nothing when clicked
    OutDev, // playback device
    InDev,  // recording device
    AppOut(u32), // the playback device of one app (its process)
    Night,  // night-light strength
    NightSchedule, // the times Night Light turns on and off
    Proxy,  // asks for the proxy address
    Pac,    // asks for the proxy script address
    Bt,     // Bluetooth radio
    Air,    // airplane mode
    Hot,    // mobile hotspot on/off
    HotName, // asks for the hotspot's network name
    HotPass, // asks for the hotspot's password
    UiLang, // the language of every WinRust program
    Look(u8), Aurora, // WinRust look settings (look.rs) and the Aurora backdrop toggle (glass/back.rs)
    BarOpt(u8), // a %APPDATA% choice of topbar, see topbar_opts
    BarFlag(u8), // a %APPDATA% toggle of topbar, see topbar_opts
    Region, // the Windows Geo location (region.rs)
    DeskIcon(u8), // a desktop-icon choice (desk_icons.rs)
    PictureScreen, LiveScreen, // which display "Choose a picture…" and the video rows act on
    LiveVolume,
    LiveSpeed,
    LiveFit,
    LivePause,
    DeskColor, // a solid color as the desktop background
    WallpaperLink, // the picture behind the link on the clipboard
    FwDomain,
    FwPrivate,
    FwPublic,
    SmartScreen,
    Pua,
    EdgeSmartScreen,
    EdgePua,
    Cfa,
    MemoryIntegrity, SysOpt(u8), Slim(u8), ServiceAct, TaskAct, // SysOpt: a System-page switch/picker, see rows/system_opts.rs; Slim: a slimming-group switch, see rows/optimize.rs; ServiceAct: the action list of the clicked service, see rows/services.rs
}

/// The languages the drop-down offers, in the order it shows them.
pub(crate) const LANGS: [winrust_common::Lang; 13] = [winrust_common::Lang::En, winrust_common::Lang::Ru, winrust_common::Lang::Ja, winrust_common::Lang::Pt, winrust_common::Lang::Zh, winrust_common::Lang::Cs, winrust_common::Lang::Es, winrust_common::Lang::De, winrust_common::Lang::Fr, winrust_common::Lang::Tr, winrust_common::Lang::ZhTw, winrust_common::Lang::Ko, winrust_common::Lang::Uk];

#[derive(Clone)]
pub(crate) enum Cmd {
    Vpn(ext::Vpn),
    CleanTemp,
    EmptyBin,
    /// Windows' own Language & region page, for the regional format.
    RegionSystem,
    /// The uninstall command, the program's icon (file, index), and its
    /// registry key: the identity a confirming second click must match.
    Uninstall(String, Option<(String, i32)>, String),
    BtPair(String),
    BtDevice(String), // a paired device: click connects, right click offers to remove it
    BtScan,
    AppsSort,
    BtFiles(&'static str), // fsquirt.exe -send / -receive
    Check,
    Install,
    InstallPicked,
    PickUpdate(String),
    Wallpaper,
    /// Opens a site with free wallpapers in the browser.
    WallpaperSite(&'static str),
    OpenShortcuts(Option<&'static str>),
    /// A live wallpaper (a video of the user's own, or one of Wallpaper Engine's): a click plays it.
    Video(live::Video),
    LiveOff,
    /// Wallpaper Engine's own window.
    Engine, MoreWalls, // MoreWalls: every wallpaper, or only the first ones again
    /// Asks for a video of the user's own and plays it.
    AddVideo,
    /// Removes one of the user's own videos after a second click on its trash button.
    RemoveVideo(String),
    ResetColors,
    OpenPage(usize),
    BarAction(u8),
    UiFont,
    ResetUiFont,
    /// Opens Windows Settings > Default apps on the page of this registered app; `true`: it is already the default.
    DefaultApps(String, bool),
    /// Defender's command line tool with these arguments.
    Defender(&'static [&'static str]),
    /// Opens a Windows Security (`windowsdefender://`) page directly.
    DefenderUri(&'static str),
    /// Asks for a folder and scans it.
    ScanFolder,
    /// Takes this file out of quarantine.
    Restore(String),
    /// Toggles a Defender setting (or opens Windows Security when Tamper Protection locks it).
    SecToggle(&'static str),
    /// Asks for a folder and adds it as a Defender exclusion.
    AddExclusion,
    /// Removes a Defender path exclusion after a second click.
    RemoveExclusion(String),
    /// A printer (a click makes it the default), its queue / properties / preferences, the add-printer wizard,
    /// a device tool by key (printers::open_tool), and Windows Settings > Printers for the rest.
    Printer(String), PrinterQueue(String), PrinterProps(String), PrinterPrefs(String), AddPrinter,
    SysTool(&'static str), NativeSettings(&'static str),
    Optimize(u8), Startup(String), EnvVar(bool, Option<String>), // EnvVar: a user environment variable by name (None: add one), see rows/env_vars.rs // Optimize: rows/optimize.rs 0 apply, 1 restore, 2 preview, 3 remove apps, 4 disable slimming groups, 5 restore them, 10+i/20+i one group // a startup entry ("u:name" HKCU / "m:name" HKLM): a click enables or disables it
    Net(netops::Action), RestorePoint, Service(String), Task(String), // Net: an action on a network adapter (enable/disable, DHCP renew, DNS/IP, category), see netops.rs; RestorePoint: create one now, see rows/restore_point.rs; Service: a service by name, its action list opens, see rows/services.rs; Task: a scheduled task by path, its action list opens, see rows/tasks.rs
}
pub(crate) struct Page {
    pub(crate) title: String,
    pub(crate) rows: Vec<Row>,
}

/// A display being dragged in the arrangement picture (desktop pixels).
pub(crate) struct ArrDrag {
    pub(crate) idx: usize,
    pub(crate) grab: (i32, i32), // pointer minus the display's corner
    pub(crate) cur: (i32, i32),  // where the corner is now
    pub(crate) moved: bool,
}

/// A drop-down list under a row: the values to choose from, the current one, and its animation.
pub(crate) struct Pick {
    pub(crate) op: Op,
    pub(crate) row: usize, // the row (or part of the overview) it belongs to
    pub(crate) at: RECT, // where that is (device px)
    pub(crate) items: Vec<String>,
    pub(crate) cur: Option<usize>,
    pub(crate) hover: Option<usize>,
    pub(crate) top: usize, // first visible item when the list is longer than PICK_MAX
    pub(crate) t0: std::time::Instant,
}

pub(crate) enum Prompt {
    Ssid, Proxy(bool), // Proxy: the proxy address (false) or the proxy script address (true)
    EnvName(bool), EnvValue(bool, String), // a new environment variable (true: system, edited elevated)'s name, then its value (the name it edits)
    /// An 802.1X network: first the user name, then the password.
    EapUser(wifi::Net),
    EapPass(wifi::Net, String),
    /// The network and whether it is a hidden one (then an empty password means an open network).
    Key(wifi::Net, bool),
    /// The mobile hotspot's network name / password.
    HotName,
    HotPass,
    /// The Night Light schedule: "HH:MM-HH:MM", empty turns it off.
    NightSchedule,
    /// A manual IP setup being typed, one field per Enter (address/prefix, gateway, DNS).
    ManualIp(netops::Action, netops::ManualDraft),
}
/// The colours of the shared WinRust style, derived once per paint.
#[derive(Clone, Copy)]
pub(crate) struct Theme {
    pub(crate) bg: u32,
    pub(crate) card: u32,
    pub(crate) sep: u32,
    pub(crate) hover: u32,
    pub(crate) accent: u32,
    pub(crate) fg: u32,
    pub(crate) dim: u32,
    pub(crate) off: u32,
    pub(crate) square: bool,
    pub(crate) glass: bool, // translucent cards over the aurora, see glass.rs
    pub(crate) light: bool,
}

/// Desktop pixels <-> device pixels of the arrangement picture.
pub(crate) struct Map {
    pub(crate) s: f32,
    pub(crate) cx: f32,
    pub(crate) cy: f32,
    pub(crate) ox: f32,
    pub(crate) oy: f32,
}

impl Map {
    pub(crate) fn dev(&self, x: i32, y: i32) -> (i32, i32) {
        ((self.ox + (x as f32 - self.cx) * self.s) as i32, (self.oy + (y as f32 - self.cy) * self.s) as i32)
    }
    pub(crate) fn desk(&self, x: i32, y: i32) -> (i32, i32) {
        (((x as f32 - self.ox) / self.s + self.cx) as i32, ((y as f32 - self.oy) / self.s + self.cy) as i32)
    }
}

pub(crate) enum Act {
    Menu(String, bool),
    Home,
    Nav(sidebar::Nav),
    Part(usize, overview::Part, RECT),
    Track(i32),
    Flip(&'static str, &'static str, u32),
    Do(Op),
    Pick(Op, usize, RECT), // open the list of values of the row at this index and place
    Slide(Dial, i32),
    Cmd(Cmd),
    Arr(i32, i32),
    Gallery(i32, u8), // x and the gallery row
    Swatch(i32),
    Wifi(wifi::Net),
    Adapter(String), // the adapter row clicked: its GUID (the expanded state is kept by GUID, not friendly name)
    SecCard(usize),
    TopbarCard(usize),
    BarPos(i32), PowerPill(i32), BarMenuChip(u8, bool, i32),
}
