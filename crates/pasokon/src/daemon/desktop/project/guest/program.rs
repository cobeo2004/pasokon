//! The guest Python program, joined from its topic files.
/// The one Python program a guest step runs.
pub(crate) const PROGRAM: &str = concat!(
    include_str!("common.py"),
    "\n",
    include_str!("begin.py"),
    "\n",
    include_str!("unpack.py"),
    "\n",
    include_str!("commit.py"),
    "\n",
    include_str!("main.py")
);
