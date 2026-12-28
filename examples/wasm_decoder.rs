//! Standalone RGB888 decoder for wasm32-unknown-unknown.
//! Build and compare both versions with `node examples/wasm_size.mjs`.
//! The host supplies the buffers by growing the exported linear memory.

#![cfg_attr(all(target_arch = "wasm32", not(feature = "std")), no_std)]
#![cfg(target_arch = "wasm32")]

#[cfg(not(feature = "std"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

/// Decode into tightly packed RGB888. Returns 1 on success and 0 on error.
///
/// # Safety
/// The host must provide valid, non-overlapping input and output regions
/// outside the module's stack and static data for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn decode(
    input: *const u8,
    input_len: usize,
    output: *mut u8,
    output_len: usize,
) -> u32 {
    let data = unsafe { core::slice::from_raw_parts(input, input_len) };
    let Some(decoder) = mpic::Decoder::<()>::new(data) else {
        return 0;
    };
    let pixels = unsafe { core::slice::from_raw_parts_mut(output, output_len) };
    decoder.decode_to_slice(pixels).is_ok() as u32
}
