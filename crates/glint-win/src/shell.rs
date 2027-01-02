//! The shell: items in its namespace, their properties and right-click menu, the catalog of all properties, opening
//! items, shortcuts, the copy engine, the Recycle Bin, File Explorer's Home, phones and cameras, the network's devices, dragging items out, news of changes it doesn't watch for, what each
//! file type has registered, the thumbnail cache, known folders, and indirect strings.

pub mod associations;
pub mod catalog;
mod context_menu;
pub mod copy_engine;
pub mod device;
pub mod drag;
mod folder_look;
pub mod home;
mod id_list;
mod indirect_string;
mod item;
mod items;
mod known_folder;
pub mod network;
mod notify;
pub mod open;
mod properties;
pub mod recycle_bin;
mod shortcut;
mod startable;
mod thumbnail_cache;

#[cfg(any(test, feature = "test-support"))]
pub use context_menu::stage as menu_stage;
pub use context_menu::{Chosen, ContextMenu, FilledMenu, MenuItems};
pub use folder_look::{item_changed, set_folder_icon};
pub(crate) use id_list::IdList;
pub use indirect_string::indirect_string;
pub use item::{PictureKind, ShellItem};
pub(crate) use item::{display_name, each_in, items_in, path_of, paths_in};
pub use items::{ItemsError, ShellItems};
pub use known_folder::{KnownFolder, is_known_folder, known_folder};
pub use notify::associations_changed;
pub use properties::{Properties, PropertyKey, Shown, ShownOrder};
pub use shortcut::Shortcut;
pub use startable::{StartList, Startable, can_be_elevated, icon_of_startable, start_startable, startables};
pub use thumbnail_cache::{Making, Thumbnail, ThumbnailCache};
