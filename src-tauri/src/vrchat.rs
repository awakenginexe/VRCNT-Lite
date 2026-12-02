//! Whether VRChat is running and receiving OSC on the port Lite sends to. Read-only: nothing is sent.
use serde::Serialize;

pub const OSC_PORT: u16 = 9000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OscStatus {
    /// VRChat is not running.
    Closed,
    /// VRChat is running but not receiving on the OSC port (OSC is off in its Action Menu).
    Off,
    /// VRChat itself is receiving on the OSC port.
    On,
}

fn classify(vrchat: &[u32], port_owners: &[u32]) -> OscStatus {
    if vrchat.is_empty() {
        OscStatus::Closed
    } else if port_owners.iter().any(|pid| vrchat.contains(pid)) {
        OscStatus::On
    } else {
        OscStatus::Off
    }
}

#[tauri::command]
pub fn osc_status() -> OscStatus {
    classify(&vrchat_pids(), &udp_port_owners(OSC_PORT))
}

#[cfg(windows)]
fn vrchat_pids() -> Vec<u32> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };
    let mut pids = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return pids;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let name = &entry.szExeFile;
            let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            if String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case("VRChat.exe") {
                pids.push(entry.th32ProcessID);
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    pids
}

#[cfg(windows)]
fn udp_port_owners(port: u16) -> Vec<u32> {
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::{
            GetExtendedUdpTable, MIB_UDP6TABLE_OWNER_PID, MIB_UDPTABLE_OWNER_PID,
            UDP_TABLE_OWNER_PID,
        },
        Networking::WinSock::{AF_INET, AF_INET6},
    };
    let mut owners = Vec::new();
    for family in [AF_INET, AF_INET6] {
        let mut size = 0u32;
        unsafe {
            GetExtendedUdpTable(
                std::ptr::null_mut(),
                &mut size,
                0,
                family as u32,
                UDP_TABLE_OWNER_PID,
                0,
            );
        }
        // u64 storage keeps the table aligned; the slack absorbs sockets opened between the two calls.
        let mut buffer = vec![0u64; (size as usize + 4096).div_ceil(8)];
        size = (buffer.len() * 8) as u32;
        let status = unsafe {
            GetExtendedUdpTable(
                buffer.as_mut_ptr().cast(),
                &mut size,
                0,
                family as u32,
                UDP_TABLE_OWNER_PID,
                0,
            )
        };
        if status != 0 {
            continue;
        }
        // Ports are stored in network byte order in the low 16 bits.
        let matches = |local_port: u32| u16::from_be(local_port as u16) == port;
        unsafe {
            if family == AF_INET {
                let table = &*buffer.as_ptr().cast::<MIB_UDPTABLE_OWNER_PID>();
                let rows =
                    std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
                owners.extend(
                    rows.iter()
                        .filter(|row| matches(row.dwLocalPort))
                        .map(|row| row.dwOwningPid),
                );
            } else {
                let table = &*buffer.as_ptr().cast::<MIB_UDP6TABLE_OWNER_PID>();
                let rows =
                    std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
                owners.extend(
                    rows.iter()
                        .filter(|row| matches(row.dwLocalPort))
                        .map(|row| row.dwOwningPid),
                );
            }
        }
    }
    owners
}

#[cfg(not(windows))]
fn vrchat_pids() -> Vec<u32> {
    Vec::new()
}

#[cfg(not(windows))]
fn udp_port_owners(_: u16) -> Vec<u32> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_needs_vrchat_itself_on_the_osc_port() {
        assert_eq!(classify(&[], &[42]), OscStatus::Closed);
        assert_eq!(classify(&[7], &[]), OscStatus::Off);
        assert_eq!(classify(&[7], &[42]), OscStatus::Off);
        assert_eq!(classify(&[7, 8], &[42, 8]), OscStatus::On);
    }

    #[cfg(windows)]
    #[test]
    fn finds_the_owner_of_a_bound_udp_port() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        assert!(udp_port_owners(port).contains(&std::process::id()));
    }
}
