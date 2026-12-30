//! The pages of `--help`.

pub(crate) const ALL: &str = "\
GFiles, from the terminal

gfiles [PATH]...                 open folders, or the folder a file is in
gfiles open [PATH]...            the same, also for a name like “state”
gfiles select PATH...            show files and folders, selected
gfiles state [--json]            what is open and selected
gfiles search WORDS...           find files and folders by name, with instant search
gfiles convert PATH... --to KIND make files into another kind

“gfiles help COMMAND” says more about one of them. “gfiles --version” prints the version.
";

pub(crate) const OPEN: &str = "\
gfiles open [--new-window] [PATH]...

Opens each folder in a tab. For a file, its folder opens with the file selected, and an archive opens like a folder.
Without a path GFiles comes to the front.

  --new-window   a window of its own for each folder
  --             what follows is a path, even if it begins with a dash
";

pub(crate) const SELECT: &str = "\
gfiles select PATH...

Opens the folder of each file or folder and selects them there. Those of one folder are selected together.
";

pub(crate) const STATE: &str = "\
gfiles state [--json]

Prints the open windows of GFiles with their tabs and what is selected in them. An asterisk marks the tab in front.
Of a folder with a password it only says that one is open.

  --json   for scripts
";

pub(crate) const CONVERT: &str = "\
gfiles convert PATH... --to KIND [--quality small|good|best] [--max PIXELS] [--no-metadata] [--json]

Makes files into another kind, beside the originals. Nothing is replaced: a name that is taken gets a number.
Pictures become one PDF together. Prints what it made. Ctrl+C stops it.

  --quality       good unless you say otherwise
  --max           the most pixels: of a picture's longer side, and of a video's shorter one
  --no-metadata   leaves out when, where and with what a picture was taken
  --json          for scripts

The kinds:
";

pub(crate) const SEARCH: &str = "\
gfiles search WORDS... [--in FOLDER]... [--limit NUMBER] [--hidden] [--json]

Finds files and folders whose names have all the words, the best matches first. It takes instant search, which is turned
on in the settings of GFiles. The words can be filters as in its search box, for example “ext:pdf”.

  --in       only below this folder. More than one is possible
  --limit    how many, 100 unless you say otherwise
  --hidden   hidden ones too
  --json     for scripts: also sizes and when they were changed, in milliseconds since 1970
";
