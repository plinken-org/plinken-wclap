//! The host's timeline for the block about to be processed.
//!
//! CLAP tells a plugin the song position, tempo and play state through
//! `clap_process.transport`: a pointer to a `clap_event_transport`, or
//! null for a host with no timeline. This crate does not know the
//! embedder's clock, so the embedder writes the 104-byte struct here once
//! per block, before that block's `pluginProcess` calls, and every plugin
//! processed until the next write is handed the same one.
//!
//! Until an embedder supplies a transport the pointer stays null — what a
//! plugin is told by a free-running host, and what this host told every
//! plugin before it carried a transport at all.
//!
//! Nothing is queued or allocated: the slot is a static, and
//! `pluginProcess` sends it to the plugin in the one copy that already
//! carries `frames_count`.

use crate::clap::event_transport::SIZE;

/// The slot an embedder writes. `hostTransportSlot` hands out its address,
/// so the layout is part of the host's ABI: a `u32` that is non-zero once
/// a transport is present, four bytes of padding, then the
/// `clap_event_transport` itself, 8-aligned.
#[repr(C, align(8))]
struct Slot {
    present: u32,
    _pad: u32,
    bytes: [u8; SIZE],
}

/// Size of the slot `hostTransportSlot` points at.
pub const SLOT_SIZE: usize = 8 + SIZE;
/// Offset of the `clap_event_transport` inside the slot.
pub const SLOT_TRANSPORT: usize = 8;

static mut SLOT: Slot = Slot {
    present: 0,
    _pad: 0,
    bytes: [0; SIZE],
};

/// Set the transport handed to every plugin processed from now on, or
/// take it away with `None` (the plugins are then told there is no
/// timeline). For an embedder that links this crate; call it once per
/// block, before the block's plugins run.
pub fn set_transport(transport: Option<&[u8; SIZE]>) {
    // SAFETY: the host runs on one thread (the audio thread of the wasm
    // module it is linked into), and no reference to the slot outlives a
    // call into this module.
    unsafe {
        let slot = &mut *core::ptr::addr_of_mut!(SLOT);
        match transport {
            Some(bytes) => {
                slot.bytes = *bytes;
                slot.present = 1;
            }
            None => slot.present = 0,
        }
    }
}

/// The transport for the block being processed, if the embedder gave one.
pub(crate) fn current() -> Option<[u8; SIZE]> {
    // SAFETY: as in `set_transport`.
    unsafe {
        let slot = &*core::ptr::addr_of!(SLOT);
        (slot.present != 0).then_some(slot.bytes)
    }
}

/// `hostTransportSlot() -> ptr`
///
/// Address of the transport slot in the host's memory, for an embedder
/// that drives the host from outside (it holds the host's `Memory`): it
/// looks the address up once and then writes the slot before each block,
/// with no call per block. See [`Slot`] for the layout.
#[no_mangle]
pub extern "C" fn hostTransportSlot() -> *mut u8 {
    core::ptr::addr_of_mut!(SLOT) as *mut u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slot_is_what_an_embedder_is_told() {
        assert_eq!(core::mem::size_of::<Slot>(), SLOT_SIZE);
        assert_eq!(core::mem::offset_of!(Slot, bytes), SLOT_TRANSPORT);
        assert_eq!(core::mem::align_of::<Slot>(), 8);
    }

    #[test]
    fn a_transport_is_absent_until_set_and_after_it_is_taken_away() {
        // One test owns the static: the two halves must not interleave.
        set_transport(None);
        assert_eq!(current(), None);

        let mut bytes = [0u8; SIZE];
        bytes[40..48].copy_from_slice(&120.0f64.to_le_bytes());
        set_transport(Some(&bytes));
        assert_eq!(current(), Some(bytes));

        // An embedder writing through the slot's address is seen the same.
        let slot = hostTransportSlot();
        unsafe {
            *slot.add(SLOT_TRANSPORT + 40) = 0x7f;
        }
        assert_eq!(current().map(|b| b[40]), Some(0x7f));

        set_transport(None);
        assert_eq!(current(), None);
    }
}
