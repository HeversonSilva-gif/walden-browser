//! The host resolves the name and packs octets. Blood decides the block.
use super::{checked, ffi};
pub(crate) use ffi::{
    walden_ResolvedAddress as Address, walden_ResolvedLocalFacts as Facts,
    walden_ResolvedLocalPlan as Plan,
};
use std::net::IpAddr;

pub(crate) fn address(ip: IpAddr) -> Address {
    let mut packed = Address {
        family: if ip.is_ipv4() { 4 } else { 6 },
        ..Address::default()
    };
    let octets = match ip {
        IpAddr::V4(ip) => ip.octets().to_vec(),
        IpAddr::V6(ip) => ip.octets().to_vec(),
    };
    let slot = |packed: &mut Address, index: usize, value: u8| match index {
        0 => packed.b0 = u32::from(value),
        1 => packed.b1 = u32::from(value),
        2 => packed.b2 = u32::from(value),
        3 => packed.b3 = u32::from(value),
        4 => packed.b4 = u32::from(value),
        5 => packed.b5 = u32::from(value),
        6 => packed.b6 = u32::from(value),
        7 => packed.b7 = u32::from(value),
        8 => packed.b8 = u32::from(value),
        9 => packed.b9 = u32::from(value),
        10 => packed.b10 = u32::from(value),
        11 => packed.b11 = u32::from(value),
        12 => packed.b12 = u32::from(value),
        13 => packed.b13 = u32::from(value),
        14 => packed.b14 = u32::from(value),
        15 => packed.b15 = u32::from(value),
        _ => {}
    };
    for (index, value) in octets.into_iter().enumerate() {
        slot(&mut packed, index, value);
    }
    packed
}

pub(crate) fn decide(facts: Facts, addresses: &[Address]) -> Plan {
    // SAFETY: facts and the packed addresses stay alive for the call.
    // Blood reads them and returns the plan by value.
    checked(unsafe { ffi::walden_resolved_local_v1(&facts, addresses.as_ptr(), addresses.len()) })
}
