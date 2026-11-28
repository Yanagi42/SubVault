pub mod ai_assist;
mod body;
pub mod classifier;
mod cli;
mod crypto;
mod engine;
mod facts;
mod file_identity;
mod fsutil;
pub mod html_dom;
mod ids;
mod inspect;
mod journal;
mod lock_contract;
mod lockfile;
pub mod mail_imap;
pub mod mime;
mod model;
pub mod ocr;
mod pdf_parse;
mod platform;
mod real_extract;
mod store;
mod subscriptions;
mod verify_package;
#[cfg(windows)]
mod windows_file_id;
#[cfg(windows)]
mod windows_lock;
pub mod workbench;

pub use model::EXIT_UNCERTAIN;

pub fn execute(args: Vec<String>) -> model::Report {
    cli::execute(args)
}
