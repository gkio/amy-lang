//! How a window of Finder looks: the file `.DS_Store` of the folder that it shows. Everyone else mounts the disk image and
//! tells Finder by AppleScript what to do, which needs a screen and the permission to control Finder. Apple does not describe
//! the file. This is what `ds_store` of dmgbuild reads and writes: a tree, here of one leaf, in blocks whose sizes are powers of two.
use crate::plist::{Plist, dict};

/// The size of the window, with its title, and of an icon. The places are the middles of the icons.
const WIDTH: u32 = 560;
const HEIGHT: u32 = 372;
const ICON: u32 = 128;
const APP: (u32, u32) = (150, 160);
const APPLICATIONS: (u32, u32) = (410, 160);

/// The link in the disk image on which people drop the app.
pub const LINK: &str = "Applications";

/// The size of the leaf as a power of two.
const LEAF: u32 = 12;

struct Record {
    file: String,
    code: &'static [u8; 4],
    /// With its type in front.
    value: Vec<u8>,
}

/// The file for a folder with an app and a link to where apps go.
pub fn window(app: &str) -> Vec<u8> {
    let window = dict([
        ("ContainerShowSidebar", Plist::Bool(false)),
        ("ShowPathbar", Plist::Bool(false)),
        ("ShowSidebar", Plist::Bool(false)),
        ("ShowStatusBar", Plist::Bool(false)),
        ("ShowTabView", Plist::Bool(false)),
        ("ShowToolbar", Plist::Bool(false)),
        ("WindowBounds", format!("{{{{200, 200}}, {{{WIDTH}, {HEIGHT}}}}}").as_str().into()),
    ]);
    // The background is the usual one of Finder, which is dark if the rest of the Mac is. A picture or a colour never is.
    let icons = dict([
        ("viewOptionsVersion", Plist::Whole(1)),
        ("arrangeBy", "none".into()),
        ("backgroundType", Plist::Whole(0)),
        ("backgroundColorRed", Plist::Real(1.0)),
        ("backgroundColorGreen", Plist::Real(1.0)),
        ("backgroundColorBlue", Plist::Real(1.0)),
        ("gridOffsetX", Plist::Real(0.0)),
        ("gridOffsetY", Plist::Real(0.0)),
        ("gridSpacing", Plist::Real(100.0)),
        ("iconSize", Plist::Real(ICON.into())),
        ("labelOnBottom", Plist::Bool(true)),
        ("scrollPositionX", Plist::Real(0.0)),
        ("scrollPositionY", Plist::Real(0.0)),
        ("showIconPreview", Plist::Bool(true)),
        ("showItemInfo", Plist::Bool(false)),
        ("textSize", Plist::Real(13.0)),
    ]);
    let blob = |bytes: &[u8]| [b"blob", &(bytes.len() as u32).to_be_bytes()[..], bytes].concat();
    let place = |(x, y): (u32, u32)| blob(&[x, y, u32::MAX, 0xffff_0000].map(u32::to_be_bytes).concat());
    let record = |file: &str, code, value| Record { file: file.to_string(), code, value };
    store(vec![
        record(".", b"bwsp", blob(&window.binary())),
        record(".", b"icvl", b"typeicnv".to_vec()),
        record(".", b"icvp", blob(&icons.binary())),
        record(".", b"vSrn", b"long\0\0\0\x01".to_vec()),
        record(LINK, b"Iloc", place(APPLICATIONS)),
        record(app, b"Iloc", place(APP)),
    ])
}

/// The whole file. Finder looks for a record by halving, so they are in its order: that of the names, and of the codes for one name.
fn store(mut records: Vec<Record>) -> Vec<u8> {
    records.sort_by_key(|record| (record.file.to_lowercase(), record.code));
    let numbers = |numbers: &[u32]| numbers.iter().flat_map(|n| n.to_be_bytes()).collect::<Vec<u8>>();
    let mut leaf = numbers(&[0, records.len() as u32]);
    for Record { file, code, value } in &records {
        let name: Vec<u8> = file.encode_utf16().flat_map(u16::to_be_bytes).collect();
        leaf.extend([&numbers(&[name.len() as u32 / 2])[..], &name, *code, value].concat());
    }
    assert!(leaf.len() <= 1 << LEAF, "a name is at most 255 letters long");

    // The blocks: 32 bytes for the head, 32 for what describes the tree, the table of blocks from 2048 on, and the leaf from 4096 on.
    const TABLE: u32 = 11;
    let tree = numbers(&[2, 0, records.len() as u32, 1, 1 << LEAF]);
    let mut table = numbers(&[3, 0, 1 << TABLE | TABLE, 32 | 5, 1 << LEAF | LEAF]);
    table.resize(8 + 256 * 4, 0);
    // Where the tree is: in block 1.
    table.extend([&numbers(&[1])[..], b"\x04DSDB", &numbers(&[1])].concat());
    // For each power of two, which blocks of this size are free: one of each that is not used above.
    for power in 0..32 {
        let free = !matches!(power, 0..=5 | TABLE | LEAF | 31);
        table.extend(if free { numbers(&[1, 1 << power]) } else { numbers(&[0]) });
    }

    // All places count from the fifth byte on.
    let mut file = numbers(&[1]);
    let mut put = |at: usize, bytes: &[u8]| {
        file.resize(4 + at, 0);
        file.extend(bytes);
    };
    let head = [b"Bud1", &numbers(&[1 << TABLE, 1 << TABLE, 1 << TABLE])[..], &numbers(&[0x100c, 0x87, 0x200b, 0])].concat();
    put(0, &head);
    put(32, &tree);
    put(1 << TABLE, &table);
    put(1 << LEAF, &leaf);
    file.resize(4 + (2 << LEAF), 0);
    file
}
