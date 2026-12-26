//! The Host layer of transport plugins (spec #2370): the host's plugin code
//! driven through its interface, with no process started.
mod addresses;
mod answers;
mod errors;
mod file_check;
mod framing;
mod growth;
mod hello;
mod input;
mod lines;
mod metadata;
mod options;
mod places;
mod prompts;
mod prompts_ending;
mod prompts_hostile;
mod reference;
mod resolve;
mod restart;
mod roles;
mod start;
mod state;
mod stderr;
mod stopping;
mod support;
mod transcripts;
mod uses;
