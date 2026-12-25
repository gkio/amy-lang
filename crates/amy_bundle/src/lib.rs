//! `amy build --app` and `--dmg`: from one `.amy` file to an app for the Mac, and to a disk image with it to give to others.
//!
//! `settings` reads what the app is called and so on, `libraries` looks what the program needs, and `plan` decides from that what to
//! do, without doing anything. `work` does it in a folder of its own, next to where the app will be. Only when it is complete, it
//! is put there, so that no failure leaves half an app or none.
mod finder;
mod hybrid;
mod libraries;
mod plan;
mod plist;
mod settings;
#[cfg(test)]
mod tests;
mod work;

use amy_common::look;
use plan::{Input, Places};
use settings::Settings;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use work::Stage;

/// What someone asked for.
pub struct Order<'a> {
    /// The program.
    pub file: &'a Path,
    /// A disk image with the app, instead of the app alone.
    pub disk: bool,
    /// Where it goes, if not next to the program under the name of the app.
    pub output: Option<&'a Path>,
    /// The certificate to sign with. Without one, the app is for this Mac and for people who trust it all the same.
    pub identity: Option<&'a str>,
    /// Under which name the keychain has someone's access to Apple's notary service.
    pub profile: Option<&'a str>,
}

/// Makes it. `compile` writes the program to a path, and has more arguments for clang.
pub fn make(order: &Order, compile: impl FnOnce(&Path, &[OsString]) -> Result<(), String>) -> Result<(), String> {
    let error = |message: String| look::error(&message);
    if !cfg!(target_os = "macos") {
        return Err(look::error("apps for the Mac can only be made on a Mac\nit has the tools for signatures and disk images"));
    }
    if order.profile.is_some() && order.identity.is_none() {
        return Err(look::error("Apple only looks at apps that are signed with a certificate\nadd `--sign=\"Developer ID Application\"`"));
    }
    let folder = order.file.parent().unwrap_or(Path::new(""));
    let settings = read(order).map_err(error)?;
    let icon = settings.icon.as_ref().map(|icon| icon_size(&folder.join(icon))).transpose().map_err(error)?;
    for path in &settings.resources {
        fs::metadata(folder.join(path)).map_err(|e| look::error(&format!("cannot read {}, which is one of the \"resources\": {e}", folder.join(path).display())))?;
    }
    let output = output(order, folder, &settings).map_err(error)?;

    let name = output.file_name().unwrap_or_default().to_string_lossy();
    let stage = Stage(output.with_file_name(format!(".{name}.{}", std::process::id())));
    let in_app = if order.disk { hybrid::name_on_disk(&settings.name) } else { Ok(settings.name.clone()) };
    let places = Places::new(&stage.0, &in_app.map_err(|e| look::error(&format!("cannot use the name {}: {e}", settings.name)))?);
    fs::create_dir_all(places.program.parent().expect("it is in the app"))
        .and_then(|()| fs::write(&places.start, include_str!("start.c")))
        .map_err(|e| look::error(&format!("cannot write next to {}: {e}", output.display())))?;
    compile(&places.program, &plan::compiler(&settings, &places))?;

    let paths = std::env::var_os("LIBRARY_PATH").unwrap_or_default();
    let folders: Vec<PathBuf> = std::env::split_paths(&paths).chain(["/usr/local/lib".into()]).collect();
    let needs = libraries::needs(&places.program, &folders).map_err(error)?;
    let input = Input { settings: &settings, folder, icon, needs: &needs, places: &places, disk: order.disk, identity: order.identity, profile: order.profile };
    work::carry_out(&plan::steps(&input)).map_err(error)?;
    let made = if order.disk { &places.disk } else { &places.app };
    work::put(made, &output).map_err(|e| look::error(&format!("cannot put {} in its place: {e}", output.display())))
}

fn read(order: &Order) -> Result<Settings, String> {
    let file = order.file.with_extension("app.json");
    let json = match fs::read_to_string(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        read => Some(read.map_err(|e| format!("cannot read {}: {e}", file.display()))?),
    };
    let settings = Settings::read(order.file, json.as_deref()).map_err(|e| format!("{}: {e}", file.display()))?;
    if order.identity.is_some() && !settings.chosen {
        return Err(format!("an app for others needs an id that stays the same, since macOS keeps under it what they allow the app\nwrite it into {}: {{ \"id\": \"com.example.counter\" }}", file.display()));
    }
    Ok(settings)
}

/// Checks a picture and returns how wide it is.
fn icon_size(path: &Path) -> Result<u32, String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read the \"icon\" {}: {e}", path.display()))?;
    // A PNG starts with its name, and a part `IHDR` that starts with the size.
    let number = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let size = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { number(16).zip(number(20)) } else { None };
    let (width, height) = size.ok_or_else(|| format!("the icon {} is no PNG\n`sips -s format png {} --out icon.png` makes one of most pictures", path.display(), path.display()))?;
    if width != height || width < plan::SMALLEST_ICON {
        return Err(format!("the icon {} is {width} × {height} pixels large\nit has to be a square of at least {} pixels, and 1024 are best", path.display(), plan::SMALLEST_ICON));
    }
    Ok(width)
}

fn output(order: &Order, folder: &Path, settings: &Settings) -> Result<PathBuf, String> {
    let kind = if order.disk { "dmg" } else { "app" };
    let output = order.output.map_or_else(|| folder.join(format!("{}.{kind}", settings.name)), Path::to_path_buf);
    if output.extension().is_none_or(|extension| extension != kind) {
        return Err(format!("{} has to end with .{kind}", output.display()));
    }
    // What is there will be deleted.
    let replaceable = if order.disk { output.is_file() } else { output.join("Contents/Info.plist").is_file() };
    if output.exists() && !replaceable {
        return Err(format!("{} is something else than what would take its place\ndelete it first, or choose another place with `-o`", output.display()));
    }
    Ok(output)
}
