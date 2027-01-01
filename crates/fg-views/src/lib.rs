//! The parts of Files' window that Glint lays out differently: the tab bar in the title bar, the navigation
//! toolbar, the sidebar tree, the home page and the status line. Each is a GPUI view over Glint's explorer, drawn
//! with Files' measures (`files-v44-masse.md` in the vault) and the Fluent palette of `fg-theme`.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

pub mod aliases;
pub mod check_box;
pub mod choices;
pub mod choose_columns;
pub mod closing;
pub mod clouds;
pub mod command_bar;
pub mod commands;
pub mod connections;
pub mod database;
mod drops;
pub mod eject;
pub mod filter_bar;
pub mod home;
pub mod hop;
pub mod kept_tabs;
pub mod keys;
pub mod layout_menu;
pub mod locked;
pub mod nav_toolbar;
pub mod network;
pub mod pin_groups;
pub mod pins;
pub mod place;
pub mod preview_window;
pub mod profiles;
pub mod properties;
pub mod quick_keys;
pub mod settings;
pub mod shelf;
pub mod sidebar;
pub mod sort_menu;
pub mod sources;
pub mod split;
pub mod tab_bar;
pub mod tab_column;
mod tab_menu;
pub mod tab_names;
pub mod tab_search;
pub mod themes;
pub mod toolbar;

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
