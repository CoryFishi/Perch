//! Isolate the undocumented Windows 11 IPolicyConfig ABI. There is no SDK
//! setter for this. Failure is reported to the UI with an option to open Settings.
use std::ffi::c_void;
use windows::Win32::Media::Audio::{ERole, eConsole, eMultimedia};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows_core::{GUID, HRESULT, HSTRING, IUnknown_Vtbl, Interface, PCWSTR};

const POLICY_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
windows_core::imp::define_interface!(
    IPolicyConfig,
    PolicyVtable,
    0xf8679f50_850a_41cf_9c72_430f290290c8
);

// Slot 13 for this IID. The Vista interface has a different layout.
// ABI reference https://docs.rs/com-policy-config/latest/src/com_policy_config/lib.rs.html
#[repr(C)]
pub struct PolicyVtable {
    base: IUnknown_Vtbl,
    format_period_mode_and_properties: [usize; 10],
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
}

fn client() -> Option<IPolicyConfig> {
    unsafe { CoCreateInstance(&POLICY_CLIENT, None, CLSCTX_INPROC_SERVER) }.ok()
}

pub(super) fn select(id: &str, selected: impl Fn(ERole) -> bool) -> Option<()> {
    let client = client()?;
    let id = HSTRING::from(id);
    apply(selected, |role| {
        // The COM reference and the validated, NUL-terminated render device
        // ID are both alive throughout this call.
        unsafe {
            (client.vtable().set_default_endpoint)(client.as_raw(), PCWSTR(id.as_ptr()), role)
        }
        .is_ok()
    })
}

fn apply(selected: impl Fn(ERole) -> bool, mut set: impl FnMut(ERole) -> bool) -> Option<()> {
    // Preserve any dedicated communications device.
    let roles = [eConsole, eMultimedia];
    for role in roles {
        if !selected(role) && !set(role) {
            return None;
        }
    }
    // The audio service can still report the old default just after success.
    // Retry the read only, with a short upper bound on worker latency.
    for delay in [0, 25, 50, 100] {
        if delay > 0 {
            std::thread::sleep(std::time::Duration::from_millis(delay));
        }
        if roles.into_iter().all(&selected) {
            return Some(());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn waits_for_default_to_propagate_without_repeating_the_write() {
        let reads = Cell::new(0);
        let mut writes = 0;
        assert!(
            apply(
                |role| {
                    if role == eMultimedia {
                        return true;
                    }
                    reads.set(reads.get() + 1);
                    reads.get() >= 3
                },
                |_| {
                    writes += 1;
                    true
                }
            )
            .is_some()
        );
        assert_eq!(writes, 1);
    }

    #[test]
    #[ignore = "read-only IPolicyConfig activation only"]
    fn live_policy_interface_exists_without_changing_any_endpoint() {
        let _apartment = super::super::Apartment::init().unwrap();
        let available = client().is_some();
        eprintln!("policy_interface={}", usize::from(available));
        assert!(available);
    }

    #[test]
    fn changes_only_requested_playback_roles_and_checks_the_result() {
        let switched = Cell::new(false);
        let result = apply(
            |role| role == eConsole || (role == eMultimedia && switched.get()),
            |role| {
                assert_eq!(role, eMultimedia);
                switched.set(true);
                true
            },
        );
        assert!(result.is_some() && switched.get());
        assert!(apply(|_| true, |_| panic!("already selected")).is_some());
        assert!(apply(|_| false, |_| true).is_none());
        assert!(apply(|_| false, |_| false).is_none());
    }
}
