//! I metodi di [`Core`](crate::Core), divisi per argomento: ogni file
//! aggiunge un blocco `impl Core`.

pub(crate) mod companion;
pub(crate) mod companion_initiative;
pub(crate) mod companion_screen;
pub(crate) mod conversation;
pub(crate) mod diagnostics;
pub(crate) mod documents;
pub(crate) mod engine;
pub(crate) mod library;
pub(crate) mod mcp_oauth;
pub(crate) mod mcp_servers;
pub(crate) mod media;
pub(crate) mod memory;
pub(crate) mod plugins;
pub(crate) mod providers;
pub(crate) mod rounds;
pub(crate) mod schedules;
pub(crate) mod sessions;
pub(crate) mod settings;
pub(crate) mod skills;
pub(crate) mod speech_files;
pub(crate) mod transcription;
pub(crate) mod voice;
