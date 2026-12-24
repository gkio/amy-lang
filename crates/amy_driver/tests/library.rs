use amy_common::phases::recorded;
use amy_driver::loader::{Loader, identity};
use std::path::Path;

/// `uncertain_functions` in the checker relies on it.
#[test]
fn the_library_is_right_and_leaves_nothing_unsaid() {
    let path = Path::new("everything.amy");
    // The others are parts of these.
    let imports: String = amy_std::MODULES.iter().filter(|(name, _)| !name.contains('/')).map(|(name, _)| format!("import {} from \"{name}\"\n", "{}")).collect();
    let mut loader = Loader::with([(identity(path).unwrap(), &*imports.leak())].into());
    let files = loader.read(path).unwrap();
    let (checked, phases) = recorded(|| files.check());
    assert_eq!(checked.err(), None);
    // What is only implied is found in one round of checking and taken into account in the next.
    assert_eq!(phases["round of checking"].count, 1, "{:?}", phases["round of checking"].items);
}
