//! Which files an app is made of, and what has to be done with which tool. This only decides: it reads and writes nothing, so
//! that a test can look at all of it on any computer.
use crate::finder;
use crate::libraries::{Asks, Library, Needs};
use crate::plist::{Plist, dict};
use crate::settings::Settings;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// One thing to do. The folders that a new file needs are made with it.
#[derive(Debug, PartialEq)]
pub enum Step {
    Write { to: PathBuf, bytes: Vec<u8> },
    /// A file, or a folder with all that is in it.
    Copy { from: PathBuf, to: PathBuf },
    Link { to: PathBuf, target: PathBuf },
    /// These do not need each other, so they run at the same time.
    Run(Vec<Tool>),
    /// Puts pictures into one icon.
    Icon { to: PathBuf, pictures: Vec<(&'static [u8; 4], PathBuf)> },
    /// See `hybrid::rename`.
    Rename(PathBuf),
    /// See `hybrid::clean`.
    Clean(PathBuf),
    /// Sends a file to Apple and waits for the answer.
    Notarize { file: PathBuf, profile: String },
}

#[derive(Debug, PartialEq)]
pub struct Tool {
    pub program: &'static str,
    pub args: Vec<OsString>,
    /// What to do if it fails, after what it says itself.
    pub hint: &'static str,
}

/// All that a plan depends on.
pub struct Input<'a> {
    pub settings: &'a Settings,
    /// The folder of the program and its settings.
    pub folder: &'a Path,
    /// How many pixels wide the icon is.
    pub icon: Option<u32>,
    pub needs: &'a Needs,
    pub places: &'a Places,
    /// What is made: a disk image, or the app alone.
    pub disk: bool,
    /// The certificate to sign with.
    pub identity: Option<&'a str>,
    pub profile: Option<&'a str>,
}

/// Where everything is until it is complete: in a folder that nothing else is in.
pub struct Places {
    folder: PathBuf,
    /// What the disk image shows.
    root: PathBuf,
    pub app: PathBuf,
    /// The compiler writes it here, so nobody has to copy it.
    pub program: PathBuf,
    /// The source for the compiler that goes to the app's files at the start.
    pub start: PathBuf,
    pub disk: PathBuf,
    raw: PathBuf,
    entitlements: PathBuf,
}

impl Places {
    /// `name` is what the files of the app are called.
    pub fn new(folder: &Path, name: &str) -> Places {
        let root = folder.join("root");
        let app = root.join(format!("{name}.app"));
        Places {
            program: app.join("Contents/MacOS").join(name),
            app,
            root,
            start: folder.join("start.c"),
            disk: folder.join("disk.dmg"),
            raw: folder.join("raw.dmg"),
            entitlements: folder.join("entitlements.plist"),
            folder: folder.to_path_buf(),
        }
    }
}

/// The sizes of an icon in pixels, and what an `.icns` file calls them. `iconutil` writes ten pictures, but those for 128, 256
/// and 512 points on a normal screen have the same pixels as others for a sharp one. The smallest ones are 16 and 32 points on a
/// sharp screen: `iconutil` turns those for a normal one into a format of its own, since Finder shows them wrongly as PNG.
const PICTURES: [(u32, &[u8; 4]); 6] = [(32, b"ic11"), (64, b"ic12"), (128, b"ic07"), (256, b"ic13"), (512, b"ic14"), (1024, b"ic10")];

/// The icon has to be at least this wide. The largest picture is only there if it is as wide as that.
pub const SMALLEST_ICON: u32 = 512;

/// With a named certificate, macOS does not let a program ask for these unless its signature says so. `Info.plist` has the text
/// that people see then, so that says which ones they are. From Apple's "Configuring the hardened runtime".
const ENTITLEMENTS: [(&str, &str); 7] = [
    ("NSMicrophone", "com.apple.security.device.audio-input"),
    ("NSCamera", "com.apple.security.device.camera"),
    ("NSLocation", "com.apple.security.personal-information.location"),
    ("NSContacts", "com.apple.security.personal-information.addressbook"),
    ("NSCalendars", "com.apple.security.personal-information.calendars"),
    ("NSPhotoLibrary", "com.apple.security.personal-information.photos-library"),
    ("NSAppleEvents", "com.apple.security.automation.apple-events"),
];

const IDENTITIES: &str = "`security find-identity -v -p codesigning` lists the certificates of this Mac";

fn tool<const N: usize>(program: &'static str, args: [&dyn AsRef<std::ffi::OsStr>; N]) -> Tool {
    Tool { program, args: args.into_iter().map(|arg| arg.as_ref().to_os_string()).collect(), hint: "" }
}

/// What clang has to be told, besides what it always is.
pub fn compiler(settings: &Settings, places: &Places) -> Vec<OsString> {
    // Room for longer names of the libraries, which `install_name_tool` cannot make later.
    let mut args = vec![format!("-mmacosx-version-min={}", settings.macos).into(), "-Wl,-headerpad_max_install_names".into()];
    if !settings.resources.is_empty() {
        args.extend(["-x".into(), "c".into(), places.start.clone().into()]);
    }
    args
}

/// Everything after the compiler, in order. The parts of an app come first, then their signatures from the inside to the
/// outside, since each one counts what is in it, and then the disk image.
pub fn steps(input: &Input) -> Vec<Step> {
    let Input { settings, needs, places, .. } = input;
    let contents = places.app.join("Contents");
    let mut steps = vec![Step::Write { to: contents.join("Info.plist"), bytes: information(input).xml().into_bytes() }];
    if !needs.libraries.is_empty() {
        steps.extend(libraries(needs, &places.program, &contents.join("Frameworks")));
    }
    if let (Some(icon), Some(pixels)) = (&settings.icon, input.icon) {
        steps.extend(pictures(&input.folder.join(icon), pixels, places, contents.join("Resources/AppIcon.icns")));
    }
    for path in &settings.resources {
        steps.push(Step::Copy { from: input.folder.join(path), to: contents.join("Resources").join(path) });
    }
    if input.disk && !settings.resources.is_empty() {
        steps.push(Step::Rename(contents.join("Resources")));
    }
    sign(input, &contents, &mut steps);
    if input.disk {
        disk(input, &mut steps);
    }
    if let Some(profile) = input.profile {
        let done = if input.disk { &places.disk } else { &places.app };
        let file = if input.disk { done.clone() } else { places.folder.join("app.zip") };
        if !input.disk {
            // Apple takes files, and an app is a folder.
            steps.push(Step::Run(vec![tool("/usr/bin/ditto", [&"-c", &"-k", &"--keepParent", done, &file])]));
        }
        steps.push(Step::Notarize { file, profile: profile.to_string() });
        // So that a Mac without a connection believes it too.
        steps.push(Step::Run(vec![tool("/usr/bin/xcrun", [&"stapler", &"staple", done])]));
    }
    steps
}

fn information(input: &Input) -> Plist {
    let Settings { name, id, version, macos, menu_bar_only, opens, plist, .. } = input.settings;
    let numbers = |version: &str| version.split('.').map(|n| n.parse().unwrap_or(0)).chain([0, 0]).take(2).collect::<Vec<u16>>();
    // An app that starts and then misses something that its libraries need is worse than one that does not start.
    let (major, minor) = input.needs.macos;
    let macos = if numbers(macos) < vec![major, minor] { format!("{major}.{minor}") } else { macos.clone() };
    let mut all: BTreeMap<String, Plist> = [
        ("CFBundleDevelopmentRegion", "en"),
        ("CFBundleDisplayName", name),
        ("CFBundleExecutable", name),
        ("CFBundleIdentifier", id),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleName", name),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", version),
        ("CFBundleVersion", version),
        ("LSMinimumSystemVersion", &macos),
        ("NSPrincipalClass", "NSApplication"),
    ]
    .map(|(key, text)| (key.to_string(), text.into()))
    .into();
    let mut add = |key: &str, value| all.insert(key.to_string(), value);
    add("NSHighResolutionCapable", Plist::Bool(true));
    if input.icon.is_some() {
        add("CFBundleIconFile", "AppIcon".into());
    }
    if *menu_bar_only {
        add("LSUIElement", Plist::Bool(true));
    }
    if !opens.is_empty() {
        let endings = opens.iter().map(|ending| ending.trim_start_matches('.').into()).collect();
        add("CFBundleDocumentTypes", Plist::List(vec![dict([
            ("CFBundleTypeExtensions", Plist::List(endings)),
            ("CFBundleTypeName", format!("{name} document").as_str().into()),
            ("CFBundleTypeRole", "Editor".into()),
            // It is offered, but what opened these files until now stays the first choice.
            ("LSHandlerRank", "Alternate".into()),
        ])]));
    }
    all.extend(plist.clone());
    Plist::Dict(all)
}

/// Copies them, and has the program and all of them ask for each other there.
fn libraries(needs: &Needs, program: &Path, folder: &Path) -> Vec<Step> {
    let rename = |file: &Path, first: [&str; 2], asks: &Asks, place: &str| {
        let changes = asks.iter().flat_map(|(asked, name)| ["-change".into(), asked.into(), format!("{place}/{name}").into()]);
        let mut args: Vec<OsString> = first.iter().filter(|arg| !arg.is_empty()).map(Into::into).collect();
        args.extend(changes);
        args.push(file.into());
        Tool { program: "/usr/bin/install_name_tool", args, hint: "a library has to be linked with `-headerpad_max_install_names`, so that a longer path fits into it" }
    };
    let mut steps = Vec::new();
    let mut tools = vec![rename(program, ["", ""], &needs.asks, "@executable_path/../Frameworks")];
    for Library { name, from, asks } in &needs.libraries {
        let to = folder.join(name);
        tools.push(rename(&to, ["-id", &format!("@rpath/{name}")], asks, "@loader_path"));
        steps.push(Step::Copy { from: from.clone(), to });
    }
    steps.push(Step::Run(tools));
    steps
}

/// Signs the libraries, and then the app with the program and a list of all files. Without a certificate, the signature only
/// says that nothing was changed since, which every program on a Mac with an ARM processor needs.
fn sign(input: &Input, contents: &Path, steps: &mut Vec<Step>) {
    let Input { settings, needs, places, .. } = input;
    let identity = input.identity.unwrap_or("-");
    let sign = |more: &[&str], path: &Path| {
        let mut args: Vec<OsString> = ["--force", "--sign", identity].map(Into::into).into();
        if input.identity.is_some() {
            args.push("--timestamp".into());
            args.extend(more.iter().map(Into::into));
        }
        // Notes that Finder and browsers attach to files would make the signature invalid.
        args.extend(["--strip-disallowed-xattrs".into(), path.into()]);
        Tool { program: "/usr/bin/codesign", args, hint: if input.identity.is_some() { IDENTITIES } else { "" } }
    };
    if !needs.libraries.is_empty() {
        steps.push(Step::Run(needs.libraries.iter().map(|library| sign(&[], &contents.join("Frameworks").join(&library.name))).collect()));
    }
    // Apple only accepts apps with the hardened runtime.
    let mut more = vec!["--options", "runtime"];
    let asks = |start: &str| settings.plist.keys().any(|key| key.starts_with(start) && key.ends_with("UsageDescription"));
    let entitlements: BTreeMap<_, _> = ENTITLEMENTS.into_iter().filter(|(start, _)| asks(start)).map(|(_, name)| (name.to_string(), Plist::Bool(true))).collect();
    let file = places.entitlements.to_string_lossy();
    if input.identity.is_some() && !entitlements.is_empty() {
        steps.push(Step::Write { to: places.entitlements.clone(), bytes: Plist::Dict(entitlements).xml().into_bytes() });
        more.extend(["--entitlements", &file]);
    }
    steps.push(Step::Run(vec![sign(&more, &places.app)]));
}

fn pictures(icon: &Path, pixels: u32, places: &Places, to: PathBuf) -> [Step; 2] {
    let mut tools = Vec::new();
    let mut pictures = Vec::new();
    for (size, kind) in PICTURES.into_iter().filter(|(size, _)| *size <= pixels) {
        if size == pixels {
            pictures.push((kind, icon.to_path_buf()));
            continue;
        }
        let picture = places.folder.join(format!("{size}.png"));
        tools.push(tool("/usr/bin/sips", [&"--resampleHeightWidth", &size.to_string(), &size.to_string(), &icon, &"--out", &picture]));
        pictures.push((kind, picture));
    }
    [Step::Run(tools), Step::Icon { to, pictures }]
}

fn disk(input: &Input, steps: &mut Vec<Step>) {
    let Places { root, app, disk, raw, .. } = input.places;
    let name = &input.settings.name;
    let app = app.file_name().unwrap_or_default().to_string_lossy();
    steps.push(Step::Link { to: root.join(finder::LINK), target: "/Applications".into() });
    steps.push(Step::Write { to: root.join(".DS_Store"), bytes: finder::window(&app) });
    steps.push(Step::Run(vec![tool("/usr/bin/hdiutil", [&"makehybrid", &"-hfs", &"-hfs-volume-name", name, &"-o", raw, root])]));
    steps.push(Step::Clean(raw.clone()));
    // For 28 MB, this format needs 0.9 s and 5.6 MB, `ULFO` 0.1 s and 7.0 MB, and the old `UDZO` 0.2 s and 7.2 MB. It is written once
    // and loaded by many. Chrome has it too. `hdiutil convert` does the same, but waits for 0.7 s if there is less than 1 MB.
    let compress = tool("/usr/sbin/diskutil", [&"image", &"create", &"from", &"--format", &"ULMO", raw, disk]);
    steps.push(Step::Run(vec![Tool { hint: "this needs macOS 14 or later", ..compress }]));
    if let Some(identity) = input.identity {
        let id = format!("{}.dmg", input.settings.id);
        let sign = tool("/usr/bin/codesign", [&"--sign", &identity, &"--timestamp", &"--identifier", &id, disk]);
        steps.push(Step::Run(vec![Tool { hint: IDENTITIES, ..sign }]));
    }
}
