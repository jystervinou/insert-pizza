//! What the cabinet is made of: the computer, and the USB devices plugged in.
//! Used for the automatic controls profile (an arcade keyboard encoder such
//! as an X-Arcade Tankstick sends MAME's classic keys) and by the assistant
//! to suggest settings.

use serde_json::{Value, json};
use std::fs;

pub struct Usb {
    pub vendor: u16,
    pub product: u16,
    pub name: String,
}

/// Keyboard encoders of arcade sticks and control panels. In their default
/// mode they type MAME's default keys (Ctrl, Alt, Space, Shift, 1, 5...).
const ENCODER_VENDORS: &[(u16, &str)] = &[
    (0xaa55, "X-Arcade"),
    (0xd209, "Ultimarc I-PAC"),
    (0x03eb, "GroovyGameGear KeyWiz"),
];
const ENCODER_NAMES: &[&str] = &[
    "x-arcade", "xgaming", "tankstick", "i-pac", "ipac", "j-pac", "mini-pac", "keywiz", "arcade keyboard",
];

pub fn usb_devices() -> Vec<Usb> {
    #[cfg(target_os = "macos")]
    {
        let Ok(output) = crate::platform::command("ioreg").args(["-p", "IOUSB", "-l", "-w0"]).output() else {
            return Vec::new();
        };
        let text = String::from_utf8_lossy(&output.stdout);
        let mut devices = Vec::new();
        let mut current: Option<Usb> = None;
        for line in text.lines() {
            if line.contains("+-o ") {
                devices.extend(current.take());
                current = Some(Usb {
                    vendor: 0,
                    product: 0,
                    name: String::new(),
                });
                continue;
            }
            let Some(device) = current.as_mut() else { continue };
            let Some((key, value)) = line.split_once(" = ") else { continue };
            let key = key.trim_matches(|c: char| c == ' ' || c == '|' || c == '"');
            let value = value.trim().trim_matches('"');
            match key {
                "idVendor" => device.vendor = value.parse().unwrap_or(0),
                "idProduct" => device.product = value.parse().unwrap_or(0),
                "USB Product Name" => device.name = value.to_owned(),
                _ => {}
            }
        }
        devices.extend(current);
        devices.retain(|device| device.vendor != 0);
        devices
    }
    #[cfg(windows)]
    {
        windows::usb_devices()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") else {
            return Vec::new();
        };
        entries
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let read = |name: &str| fs::read_to_string(path.join(name)).ok().map(|text| text.trim().to_owned());
                Some(Usb {
                    vendor: u16::from_str_radix(&read("idVendor")?, 16).ok()?,
                    product: u16::from_str_radix(&read("idProduct")?, 16).ok()?,
                    name: read("product").unwrap_or_default(),
                })
            })
            .collect()
    }
}

/// Name of a plugged arcade keyboard encoder, if any.
pub fn arcade_encoder(devices: &[Usb]) -> Option<String> {
    devices.iter().find_map(|device| {
        let lower = device.name.to_lowercase();
        ENCODER_VENDORS
            .iter()
            .find(|(vendor, _)| *vendor == device.vendor && (*vendor != 0x03eb || lower.contains("keywiz")))
            .map(|(_, name)| {
                if device.name.is_empty() { (*name).to_owned() } else { device.name.clone() }
            })
            .or_else(|| ENCODER_NAMES.iter().any(|hint| lower.contains(hint)).then(|| device.name.clone()))
    })
}

/// A computer that is only an arcade: a Raspberry Pi, or Linux started
/// straight into the selector with no desktop around it. Macs, Windows PCs
/// and Linux desktops (Omarchy, GNOME, KDE...) are computers first: laptop
/// keys and a window until the owner says otherwise. Omarchy runs on a
/// Raspberry Pi 4 too, and there it is a computer like any other.
pub fn cabinet() -> bool {
    if cfg!(any(target_os = "macos", windows)) {
        return false;
    }
    let raspberry = read("/proc/device-tree/model")
        .or_else(|| read("/sys/firmware/devicetree/base/model"))
        .is_some_and(|model| model.contains("Raspberry Pi"));
    let desktop = ["WAYLAND_DISPLAY", "DISPLAY", "XDG_CURRENT_DESKTOP"]
        .into_iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
    let omarchy = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|names| names.contains("Hyprland"));
    (raspberry && !omarchy) || !desktop
}

/// Desktops that put a new window beside the others rather than over them:
/// Omarchy's Hyprland, sway, i3, niri... A game in a window would get half the
/// screen there, so games take the whole screen even when the selector is in
/// a window; when the game ends, the selector is back as it was.
pub fn tiling() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|names| tiling_desktop(&names))
}

fn tiling_desktop(names: &str) -> bool {
    const TILING: &[&str] = &["Hyprland", "sway", "i3", "niri", "river", "qtile", "bspwm", "dwm", "awesome"];
    names.split(':').any(|name| TILING.iter().any(|tiler| name.trim().eq_ignore_ascii_case(tiler)))
}

/// A laptop running on its battery, or saving power: it slows its graphics
/// chip down, so a game's speed then says nothing about the computer.
pub fn saving_power() -> bool {
    if cfg!(target_os = "macos") {
        let battery = command("pmset", &["-g", "batt"]).is_some_and(|text| text.contains("'Battery Power'"));
        let low_power = command("pmset", &["-g"]).is_some_and(|text| {
            text.lines().any(|line| {
                let mut words = line.split_whitespace();
                words.next() == Some("lowpowermode") && words.next() == Some("1")
            })
        });
        return battery || low_power;
    }
    #[cfg(windows)]
    {
        windows::saving_power()
    }
    #[cfg(not(windows))]
    linux_saving_power()
}

/// Linux: a battery present while no mains supply is online.
#[cfg(not(windows))]
fn linux_saving_power() -> bool {
    let Ok(supplies) = fs::read_dir("/sys/class/power_supply") else { return false };
    let (mut battery, mut mains) = (false, false);
    for supply in supplies.flatten() {
        let path = supply.path();
        let kind = read(&path.join("type").to_string_lossy()).unwrap_or_default();
        match kind.as_str() {
            "Battery" => battery = true,
            "Mains" | "USB" => mains |= read(&path.join("online").to_string_lossy()).as_deref() == Some("1"),
            _ => {}
        }
    }
    battery && !mains
}

fn read(path: &str) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|text| text.trim_matches(char::from(0)).trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn command(program: &str, args: &[&str]) -> Option<String> {
    let output = crate::platform::command(program).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|text| !text.is_empty())
}

/// The computer: model, memory, and on a Raspberry Pi its temperature and
/// throttling state.
pub fn computer() -> Value {
    #[cfg(target_os = "macos")]
    {
        json!({
            "os": format!("macOS {}", command("sw_vers", &["-productVersion"]).unwrap_or_default()),
            "model": command("sysctl", &["-n", "hw.model"]),
            "cpu": command("sysctl", &["-n", "machdep.cpu.brand_string"]),
            "memory_gb": command("sysctl", &["-n", "hw.memsize"])
                .and_then(|bytes| bytes.parse::<u64>().ok())
                .map(|bytes| bytes / (1 << 30)),
        })
    }
    #[cfg(windows)]
    {
        windows::computer()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let memory_gb = read("/proc/meminfo").and_then(|text| {
            text.lines()
                .find(|line| line.starts_with("MemTotal:"))
                .and_then(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok())
                .map(|kb| kb / (1 << 20))
        });
        let temperature = read("/sys/class/thermal/thermal_zone0/temp")
            .and_then(|milli| milli.parse::<f32>().ok())
            .map(|milli| milli / 1000.0);
        json!({
            "os": read("/etc/os-release").and_then(|text| text.lines()
                .find_map(|line| line.strip_prefix("PRETTY_NAME=").map(|name| name.trim_matches('"').to_owned()))),
            "model": read("/proc/device-tree/model"),
            "memory_gb": memory_gb,
            "temperature_c": temperature,
            "throttled": command("vcgencmd", &["get_throttled"]),
        })
    }
}

pub fn usb_report(devices: &[Usb]) -> Value {
    Value::Array(
        devices
            .iter()
            .filter(|device| !device.name.to_lowercase().contains("hub"))
            .map(|device| {
                json!({
                    "name": device.name,
                    "id": format!("{:04x}:{:04x}", device.vendor, device.product),
                })
            })
            .collect(),
    )
}

/// Windows: USB devices through SetupAPI, power and memory from the system.
#[cfg(windows)]
mod windows {
    use super::{Usb, command};
    use serde_json::{Value, json};
    use std::mem::{size_of, size_of_val};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA, SPDRP_DEVICEDESC, SPDRP_HARDWAREID, SetupDiDestroyDeviceInfoList,
                SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW, SetupDiGetDeviceRegistryPropertyW,
            },
            Properties::{DEVPKEY_Device_BusReportedDeviceDesc, DEVPROP_TYPE_STRING},
        },
        System::{
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        },
    };

    /// The USB devices plugged in: vendor and product from the hardware id
    /// ("USB\VID_AA55&PID_0101..."), the name the device gives itself.
    pub fn usb_devices() -> Vec<Usb> {
        let enumerator: Vec<u16> = "USB\0".encode_utf16().collect();
        let mut devices = Vec::new();
        // SAFETY: the device list is destroyed before returning, and every
        // buffer is passed with its size in bytes.
        unsafe {
            let set = SetupDiGetClassDevsW(null(), enumerator.as_ptr(), null_mut(), DIGCF_PRESENT | DIGCF_ALLCLASSES);
            if set == -1 {
                return devices;
            }
            let mut buffer = [0u16; 512];
            let size = size_of_val(&buffer) as u32;
            for index in 0.. {
                let mut device = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
                if SetupDiEnumDeviceInfo(set, index, &mut device) == 0 {
                    break;
                }
                let mut property = |id| {
                    buffer[0] = 0;
                    let read = SetupDiGetDeviceRegistryPropertyW(set, &device, id, null_mut(), buffer.as_mut_ptr().cast(), size, null_mut());
                    (read != 0).then(|| text(&buffer))
                };
                let ids = property(SPDRP_HARDWAREID).unwrap_or_default();
                let (Some(vendor), Some(product)) = (hex_after(&ids, "VID_"), hex_after(&ids, "PID_")) else {
                    continue;
                };
                let description = property(SPDRP_DEVICEDESC).unwrap_or_default();
                let mut kind = 0;
                buffer[0] = 0;
                let reported = SetupDiGetDevicePropertyW(
                    set,
                    &device,
                    &DEVPKEY_Device_BusReportedDeviceDesc,
                    &mut kind,
                    buffer.as_mut_ptr().cast(),
                    size,
                    null_mut(),
                    0,
                ) != 0
                    && kind == DEVPROP_TYPE_STRING;
                // The name in the device itself ("X-Arcade"), not Windows'
                // generic one ("USB Input Device").
                let name = if reported { text(&buffer) } else { description };
                devices.push(Usb { vendor, product, name });
            }
            SetupDiDestroyDeviceInfoList(set);
        }
        devices
    }

    /// The first string in `units`.
    fn text(units: &[u16]) -> String {
        let end = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
        String::from_utf16_lossy(&units[..end]).trim().to_owned()
    }

    /// The four hex digits after `key` in a hardware id.
    fn hex_after(ids: &str, key: &str) -> Option<u16> {
        let at = ids.to_ascii_uppercase().find(key)? + key.len();
        u16::from_str_radix(ids.get(at..at + 4)?, 16).ok()
    }

    /// On its battery, or with the battery saver on.
    pub fn saving_power() -> bool {
        // SAFETY: Windows fills the struct it is given.
        let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        let known = unsafe { GetSystemPowerStatus(&mut status) } != 0;
        known && (status.ACLineStatus == 0 || status.SystemStatusFlag == 1)
    }

    pub fn computer() -> Value {
        // SAFETY: Windows fills the struct it is given, of the size announced.
        let mut memory: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        memory.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        let memory_gb = (unsafe { GlobalMemoryStatusEx(&mut memory) } != 0).then_some(memory.ullTotalPhys / (1 << 30));
        // "    ProcessorNameString    REG_SZ    Intel(R) Core(TM) i5..."
        let registry = |key: &str, value: &str| {
            command("reg", &["query", key, "/v", value]).and_then(|text| {
                text.lines().find_map(|line| {
                    let rest = line.trim().strip_prefix(value)?.trim_start().strip_prefix("REG_SZ")?;
                    Some(rest.trim().to_owned())
                })
            })
        };
        json!({
            "os": command("cmd", &["/c", "ver"]),
            "model": registry(r"HKLM\HARDWARE\DESCRIPTION\System\BIOS", "SystemProductName"),
            "cpu": registry(r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString"),
            "memory_gb": memory_gb,
        })
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn reads_hardware_ids() {
            assert_eq!(super::hex_after("USB\\VID_AA55&PID_0101&REV_0001", "VID_"), Some(0xaa55));
            assert_eq!(super::hex_after("USB\\VID_AA55&PID_0101&REV_0001", "PID_"), Some(0x0101));
            assert_eq!(super::hex_after("USB\\ROOT_HUB30", "VID_"), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_arcade_encoders() {
        let devices = vec![
            Usb { vendor: 0x05ac, product: 0x0250, name: "Apple Internal Keyboard".into() },
            Usb { vendor: 0xaa55, product: 0x0101, name: "".into() },
        ];
        assert_eq!(arcade_encoder(&devices).as_deref(), Some("X-Arcade"));
        let devices = vec![Usb { vendor: 0x1234, product: 1, name: "Ultimarc I-PAC 2".into() }];
        assert!(arcade_encoder(&devices).is_some());
        assert!(arcade_encoder(&[]).is_none());
    }

    #[test]
    fn knows_tiling_desktops() {
        assert!(tiling_desktop("Hyprland"));
        assert!(tiling_desktop("sway"));
        assert!(tiling_desktop("niri:GNOME"));
        assert!(!tiling_desktop("GNOME"));
        assert!(!tiling_desktop("KDE"));
        assert!(!tiling_desktop("ubuntu:GNOME"));
        assert!(!tiling_desktop(""));
    }
}
