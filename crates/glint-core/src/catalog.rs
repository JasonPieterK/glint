//! Fixed tables: Windows Settings pages and system tools. All entries only open something.
use glint_win::near;

/// (`ms-settings:` page, English and Indonesian names).
pub const SETTINGS: &[(&str, &[&str])] = &[
    ("display", &["display", "screen", "layar", "tampilan"]),
    ("nightlight", &["night light", "cahaya malam"]),
    ("sound", &["sound", "audio", "suara"]),
    (
        "notifications",
        &["notification", "notifications", "notifikasi"],
    ),
    (
        "quiethours",
        &["focus", "focus assist", "do not disturb", "jangan ganggu"],
    ),
    ("powersleep", &["power", "power and sleep", "sleep", "daya"]),
    ("batterysaver", &["battery", "battery saver", "baterai"]),
    ("storagesense", &["storage", "penyimpanan"]),
    ("savelocations", &["save locations", "lokasi penyimpanan"]),
    ("multitasking", &["multitasking"]),
    ("project", &["projection", "projecting", "proyeksi"]),
    ("clipboard", &["clipboard", "papan klip"]),
    ("remotedesktop", &["remote desktop"]),
    ("about", &["about", "system info", "tentang"]),
    ("bluetooth", &["bluetooth"]),
    (
        "connecteddevices",
        &["devices", "connected devices", "perangkat"],
    ),
    ("printers", &["printer", "printers", "pencetak"]),
    ("mousetouchpad", &["mouse", "tetikus"]),
    ("devices-touchpad", &["touchpad", "panel sentuh"]),
    ("typing", &["typing", "keyboard", "papan ketik", "mengetik"]),
    ("pen", &["pen", "pen and ink", "pena"]),
    ("autoplay", &["autoplay", "putar otomatis"]),
    ("usb", &["usb"]),
    ("camera", &["camera", "kamera"]),
    ("network-status", &["network", "internet", "jaringan"]),
    ("network-wifi", &["wifi", "wi-fi"]),
    ("network-ethernet", &["ethernet", "lan"]),
    ("network-vpn", &["vpn"]),
    ("network-proxy", &["proxy", "proksi"]),
    ("network-airplanemode", &["airplane mode", "mode pesawat"]),
    ("network-mobilehotspot", &["hotspot", "mobile hotspot"]),
    ("network-cellular", &["cellular", "seluler"]),
    ("datausage", &["data usage", "penggunaan data"]),
    ("personalization", &["personalization", "personalisasi"]),
    (
        "personalization-background",
        &["background", "wallpaper", "latar belakang"],
    ),
    (
        "personalization-colors",
        &["color", "colors", "colour", "warna"],
    ),
    ("themes", &["theme", "themes", "tema"]),
    ("lockscreen", &["lock screen", "layar kunci"]),
    (
        "personalization-start",
        &["start", "start menu", "menu mulai"],
    ),
    ("taskbar", &["taskbar", "bilah tugas"]),
    ("fonts", &["font", "fonts", "huruf"]),
    (
        "appsfeatures",
        &["app", "apps", "installed apps", "aplikasi"],
    ),
    (
        "defaultapps",
        &[
            "default app",
            "default apps",
            "aplikasi default",
            "aplikasi bawaan",
        ],
    ),
    (
        "startupapps",
        &[
            "startup",
            "startup apps",
            "aplikasi startup",
            "aplikasi awal",
        ],
    ),
    ("optionalfeatures", &["optional features", "fitur opsional"]),
    (
        "appsforwebsites",
        &["apps for websites", "aplikasi untuk situs web"],
    ),
    ("yourinfo", &["account", "accounts", "your info", "akun"]),
    (
        "emailandaccounts",
        &["email", "email and accounts", "email dan akun"],
    ),
    (
        "signinoptions",
        &[
            "sign-in",
            "sign-in options",
            "sign in options",
            "opsi masuk",
        ],
    ),
    (
        "otherusers",
        &["other users", "family", "pengguna lain", "keluarga"],
    ),
    ("workplace", &["work or school", "kantor atau sekolah"]),
    ("sync", &["sync", "sinkronisasi"]),
    ("backup", &["backup", "cadangan"]),
    (
        "dateandtime",
        &[
            "date and time",
            "date",
            "time",
            "tanggal dan waktu",
            "waktu",
        ],
    ),
    ("regionformatting", &["region", "wilayah"]),
    ("regionlanguage", &["language", "bahasa"]),
    ("speech", &["speech", "ucapan"]),
    ("gaming-gamebar", &["game bar"]),
    ("gaming-gamemode", &["game mode", "gaming", "mode game"]),
    (
        "easeofaccess-display",
        &["accessibility", "text size", "aksesibilitas", "ukuran teks"],
    ),
    ("easeofaccess-magnifier", &["magnifier", "kaca pembesar"]),
    ("easeofaccess-narrator", &["narrator", "narator"]),
    (
        "easeofaccess-highcontrast",
        &["contrast", "high contrast", "kontras"],
    ),
    ("easeofaccess-closedcaptioning", &["captions", "takarir"]),
    (
        "easeofaccess-keyboard",
        &["keyboard accessibility", "aksesibilitas keyboard"],
    ),
    ("easeofaccess-mouse", &["mouse pointer", "penunjuk mouse"]),
    ("gaming-gamedvr", &["captures", "tangkapan game"]),
    (
        "easeofaccess-visualeffects",
        &["visual effects", "efek visual"],
    ),
    (
        "easeofaccess-colorfilter",
        &["color filters", "filter warna"],
    ),
    (
        "easeofaccess-audio",
        &["audio accessibility", "aksesibilitas audio"],
    ),
    (
        "easeofaccess-speechrecognition",
        &["voice access", "speech recognition", "pengenalan suara"],
    ),
    ("easeofaccess-cursor", &["text cursor", "kursor teks"]),
    ("search-permissions", &["search", "pencarian"]),
    ("privacy", &["privacy", "privasi"]),
    ("privacy-general", &["general privacy", "privasi umum"]),
    (
        "privacy-location",
        &["location", "location privacy", "lokasi"],
    ),
    ("privacy-webcam", &["camera privacy", "privasi kamera"]),
    (
        "privacy-microphone",
        &["microphone", "mic", "microphone privacy", "mikrofon"],
    ),
    (
        "privacy-notifications",
        &["notification privacy", "privasi notifikasi"],
    ),
    (
        "privacy-accountinfo",
        &["account info privacy", "privasi info akun"],
    ),
    ("privacy-contacts", &["contacts privacy", "privasi kontak"]),
    (
        "privacy-calendar",
        &["calendar privacy", "privasi kalender"],
    ),
    (
        "privacy-documents",
        &["documents privacy", "privasi dokumen"],
    ),
    ("privacy-pictures", &["pictures privacy", "privasi gambar"]),
    ("privacy-videos", &["videos privacy", "privasi video"]),
    (
        "privacy-broadfilesystemaccess",
        &["file system privacy", "privasi sistem file"],
    ),
    (
        "privacy-appdiagnostics",
        &["app diagnostics", "diagnostik aplikasi"],
    ),
    ("windowsupdate", &["update", "windows update", "pembaruan"]),
    (
        "windowsupdate-history",
        &["update history", "riwayat pembaruan"],
    ),
    (
        "windowsupdate-options",
        &["advanced update", "update options", "opsi pembaruan"],
    ),
    (
        "delivery-optimization",
        &["delivery optimization", "pengoptimalan pengiriman"],
    ),
    (
        "windowsdefender",
        &["security", "windows security", "keamanan"],
    ),
    ("troubleshoot", &["troubleshoot", "pemecahan masalah"]),
    ("recovery", &["recovery", "pemulihan"]),
    ("activation", &["activation", "aktivasi"]),
    (
        "findmydevice",
        &["find my device", "temukan perangkat saya"],
    ),
    ("developers", &["developer", "developers", "pengembang"]),
];

/// (what the shell opens, names). Said with "open", "buka" or "show".
pub const TOOLS: &[(&str, &[&str])] = &[
    (
        "taskmgr.exe",
        &["task manager", "pengelola tugas", "manajer tugas"],
    ),
    ("control.exe", &["control panel", "panel kontrol"]),
    (
        "devmgmt.msc",
        &["device manager", "pengelola perangkat", "manajer perangkat"],
    ),
    ("diskmgmt.msc", &["disk management", "manajemen disk"]),
    ("services.msc", &["services", "layanan"]),
    ("cmd.exe", &["command prompt", "cmd", "prompt perintah"]),
    ("powershell.exe", &["powershell", "power shell"]),
    (
        "shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}",
        &["run", "run dialog", "jalankan"],
    ),
    ("ms-settings:windowsupdate", &["windows update"]),
    (
        "shell:downloads",
        &["downloads", "download", "unduhan", "folder unduhan"],
    ),
    (
        "shell:personal",
        &["documents", "dokumen", "folder dokumen"],
    ),
    (
        "shell:my pictures",
        &["pictures", "gambar", "folder gambar"],
    ),
    (
        "shell:desktop",
        &["desktop", "desktop folder", "folder desktop"],
    ),
    (
        "shell:mycomputerfolder",
        &["this pc", "my computer", "komputer ini", "pc ini"],
    ),
    (
        "shell:recyclebinfolder",
        &["recycle bin", "tempat sampah", "keranjang sampah"],
    ),
];

fn find(table: &'static [(&str, &[&str])], name: &str) -> Option<&'static str> {
    table.iter().find(|(_, n)| n.contains(&name)).map(|e| e.0)
}

/// Apps people name most; a small typo in one still opens it.
const COMMON: &[&str] = &[
    "chrome",
    "calculator",
    "kalkulator",
    "notepad",
    "spotify",
    "firefox",
    "whatsapp",
    "settings",
];

pub(crate) fn is_common(name: &str) -> bool {
    COMMON.contains(&name)
}

/// The common app a misspelt name means.
pub fn common_typo(name: &str) -> Option<&'static str> {
    if COMMON.contains(&name) {
        return None;
    }
    COMMON.iter().copied().find(|c| near(name, c))
}

/// The only target whose name is one typo from `name`. None when two targets fit.
fn find_near(table: &'static [(&str, &[&str])], name: &str) -> Option<&'static str> {
    let mut hits = table
        .iter()
        .filter(|(_, n)| n.iter().any(|n| near(name, n)))
        .map(|e| e.0);
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

/// What a lowercase phrase opens: "open display settings", "buka pengaturan suara", "buka unduhan".
pub fn lookup(text: &str) -> Option<String> {
    search(text, find)
}

/// `lookup` for a phrase with one typo. Only with "open", "buka" or "show".
pub fn lookup_near(text: &str) -> Option<String> {
    ["open ", "buka ", "show ", "tampilkan "]
        .iter()
        .any(|p| text.starts_with(p))
        .then(|| search(text, find_near))?
}

type Find = fn(&'static [(&str, &[&str])], &str) -> Option<&'static str>;

fn search(text: &str, find: Find) -> Option<String> {
    let rest = ["open ", "buka ", "show ", "tampilkan "]
        .iter()
        .find_map(|p| text.strip_prefix(p));
    let name = rest.unwrap_or(text);
    // The Settings app itself, not the Apps page.
    if name == "the settings app" {
        return None;
    }
    let name = name.strip_prefix("the ").unwrap_or(name);
    // "my computer" is a name; "my downloads" is not.
    let name = match name.strip_prefix("my ") {
        Some(rest) if name != "my computer" => rest,
        _ => name,
    };
    let topic = [" settings", " setting"]
        .iter()
        .find_map(|s| name.strip_suffix(s))
        .or_else(|| {
            ["settings for ", "settings ", "pengaturan ", "setelan "]
                .iter()
                .find_map(|p| name.strip_prefix(p))
        });
    if let Some(page) = topic.and_then(|t| find(SETTINGS, t)) {
        return Some(format!("ms-settings:{page}"));
    }
    rest?;
    find(TOOLS, name)
        .or_else(|| find(TOOLS, name.strip_suffix(" folder")?))
        .map(str::to_string)
}
