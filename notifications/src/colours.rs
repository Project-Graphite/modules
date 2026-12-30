use serde::Deserialize;
use std::sync::{Mutex, PoisonError};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Colours {
    pub surface: u32,
    pub ink: u32,
    pub muted: u32,
    pub outline: u32,
    pub raised: u32,
    pub pointed: u32,
    pub field: u32,
    pub done: u32,
    pub warning: u32,
}

const GRAPHITE: Colours = Colours {
    surface: 0x24242a,
    ink: 0xd0d0d6,
    muted: 0xa6a6b0,
    outline: 0x45454e,
    raised: 0x33333a,
    pointed: 0x45454e,
    field: 0x1a1a1e,
    done: 0x46b97a,
    warning: 0xd7a54a,
};

static CHOSEN: Mutex<Colours> = Mutex::new(GRAPHITE);

impl Default for Colours {
    fn default() -> Self {
        GRAPHITE
    }
}

impl Colours {
    pub(crate) fn chosen() -> Self {
        *CHOSEN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn wear(self) {
        *CHOSEN.lock().unwrap_or_else(PoisonError::into_inner) = self;
    }
}
