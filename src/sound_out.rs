//! Where the sound goes: this computer's speakers, the TV (HDMI,
//! DisplayPort), a headset... MAME, the menu sounds and the voice lines all
//! play on the system's default output, so Insert Pizza switches that output
//! while it shows the arcade on a TV, and puts the owner's choice back after.

/// One sound output of this computer.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    /// The system's identifier (a CoreAudio device id, a PulseAudio sink name).
    pub id: String,
    /// The name people see, like "LG TV SSCR2" or "MacBook Pro Speakers".
    pub name: String,
    /// Sound carried by a screen cable (HDMI, DisplayPort): a TV's speakers.
    pub screen: bool,
}

/// The output to use for `choice` ("auto" or an output's name) while the
/// arcade is shown on `display` (None: in a window, or on the computer's own
/// screen). None leaves the system's output alone.
pub fn pick<'a>(outputs: &'a [Output], choice: &str, display: Option<&str>) -> Option<&'a Output> {
    if choice != "auto" {
        let choice = choice.to_lowercase();
        return outputs.iter().find(|output| output.name.to_lowercase() == choice);
    }
    let display = display?.to_lowercase();
    // macOS and PipeWire name a TV's sound after the TV.
    outputs
        .iter()
        .find(|output| {
            let name = output.name.to_lowercase();
            !display.is_empty() && (name.contains(&display) || display.contains(&name))
        })
        .or_else(|| {
            let mut screens = outputs.iter().filter(|output| output.screen);
            match (screens.next(), screens.next()) {
                (Some(only), None) => Some(only),
                _ => None,
            }
        })
}

/// Switches the system output and puts the owner's own choice back.
#[derive(Default)]
pub struct Switcher {
    /// The output the owner had before Insert Pizza changed it.
    original: Option<String>,
}

impl Switcher {
    /// Use `target`, or the owner's own output again when None.
    pub fn apply(&mut self, target: Option<&Output>) {
        let current = system::default_output();
        match target {
            Some(target) => {
                if current.as_deref() == Some(target.id.as_str()) {
                    return;
                }
                if self.original.is_none() {
                    self.original = current;
                }
                system::set_default_output(&target.id);
            }
            None => self.restore(),
        }
    }

    pub fn restore(&mut self) {
        if let Some(original) = self.original.take() {
            if system::outputs().iter().any(|output| output.id == original) {
                system::set_default_output(&original);
            }
        }
    }
}

impl Drop for Switcher {
    fn drop(&mut self) {
        self.restore();
    }
}

pub fn outputs() -> Vec<Output> {
    system::outputs()
}

#[cfg(target_os = "macos")]
mod system {
    use super::Output;
    use std::ffi::{c_char, c_void};

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }

    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectGetPropertyDataSize(object: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32) -> i32;
        fn AudioObjectGetPropertyData(object: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
        fn AudioObjectSetPropertyData(object: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: u32, data: *const c_void) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(string: *const c_void, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
        fn CFRelease(object: *const c_void);
    }

    const fn code(text: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*text)
    }
    const SYSTEM: u32 = 1;
    const GLOBAL: u32 = code(b"glob");
    const OUTPUT: u32 = code(b"outp");
    const DEVICES: u32 = code(b"dev#");
    const DEFAULT_OUTPUT: u32 = code(b"dOut");
    const NAME: u32 = code(b"lnam");
    const STREAMS: u32 = code(b"stm#");
    const TRANSPORT: u32 = code(b"tran");
    const UTF8: u32 = 0x0800_0100;

    fn size(object: u32, selector: u32, scope: u32) -> Option<u32> {
        let address = Address { selector, scope, element: 0 };
        let mut size = 0u32;
        let status = unsafe { AudioObjectGetPropertyDataSize(object, &address, 0, std::ptr::null(), &mut size) };
        (status == 0).then_some(size)
    }

    fn read<T: Copy + Default>(object: u32, selector: u32, scope: u32) -> Option<T> {
        let address = Address { selector, scope, element: 0 };
        let mut value = T::default();
        let mut size = std::mem::size_of::<T>() as u32;
        let status = unsafe { AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, (&mut value as *mut T).cast()) };
        (status == 0).then_some(value)
    }

    fn name(device: u32) -> Option<String> {
        let address = Address { selector: NAME, scope: GLOBAL, element: 0 };
        let mut string: *const c_void = std::ptr::null();
        let mut size = std::mem::size_of::<*const c_void>() as u32;
        let status = unsafe { AudioObjectGetPropertyData(device, &address, 0, std::ptr::null(), &mut size, (&mut string as *mut *const c_void).cast()) };
        if status != 0 || string.is_null() {
            return None;
        }
        let mut buffer = [0 as c_char; 256];
        let ok = unsafe { CFStringGetCString(string, buffer.as_mut_ptr(), buffer.len() as isize, UTF8) };
        unsafe { CFRelease(string) };
        (ok != 0).then(|| unsafe { std::ffi::CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy().into_owned())
    }

    pub fn outputs() -> Vec<Output> {
        let Some(bytes) = size(SYSTEM, DEVICES, GLOBAL) else { return Vec::new() };
        let mut devices = vec![0u32; bytes as usize / 4];
        let address = Address { selector: DEVICES, scope: GLOBAL, element: 0 };
        let mut size = bytes;
        let status = unsafe { AudioObjectGetPropertyData(SYSTEM, &address, 0, std::ptr::null(), &mut size, devices.as_mut_ptr().cast()) };
        if status != 0 {
            return Vec::new();
        }
        devices.truncate(size as usize / 4);
        devices
            .into_iter()
            .filter(|&device| self::size(device, STREAMS, OUTPUT).is_some_and(|size| size > 0))
            .filter_map(|device| {
                let transport = read::<u32>(device, TRANSPORT, GLOBAL).unwrap_or(0);
                Some(Output { id: device.to_string(), name: name(device)?, screen: transport == code(b"hdmi") || transport == code(b"dprt") })
            })
            .collect()
    }

    pub fn default_output() -> Option<String> {
        read::<u32>(SYSTEM, DEFAULT_OUTPUT, GLOBAL).filter(|&device| device != 0).map(|device| device.to_string())
    }

    pub fn set_default_output(id: &str) {
        let Ok(device) = id.parse::<u32>() else { return };
        let address = Address { selector: DEFAULT_OUTPUT, scope: GLOBAL, element: 0 };
        unsafe {
            AudioObjectSetPropertyData(SYSTEM, &address, 0, std::ptr::null(), 4, (&device as *const u32).cast());
        }
    }
}

#[cfg(target_os = "linux")]
mod system {
    //! PipeWire and PulseAudio, through pactl.
    use super::Output;
    use std::process::Command;

    fn pactl(args: &[&str]) -> Option<String> {
        let output = crate::platform::command("pactl").args(args).output().ok()?;
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    }

    pub fn outputs() -> Vec<Output> {
        let mut outputs: Vec<Output> = Vec::new();
        for line in pactl(&["list", "sinks"]).unwrap_or_default().lines() {
            let line = line.trim();
            if let Some(name) = line.strip_prefix("Name: ") {
                let screen = name.contains("hdmi") || name.contains("HDMI") || name.contains("displayport");
                outputs.push(Output { id: name.to_owned(), name: name.to_owned(), screen });
            } else if let (Some(description), Some(last)) = (line.strip_prefix("Description: "), outputs.last_mut()) {
                last.name = description.to_owned();
            }
        }
        outputs
    }

    pub fn default_output() -> Option<String> {
        pactl(&["get-default-sink"]).map(|name| name.trim().to_owned()).filter(|name| !name.is_empty())
    }

    pub fn set_default_output(id: &str) {
        let _ = pactl(&["set-default-sink", id]);
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod system {
    use super::Output;
    pub fn outputs() -> Vec<Output> {
        Vec::new()
    }
    pub fn default_output() -> Option<String> {
        None
    }
    pub fn set_default_output(_: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(name: &str, screen: bool) -> Output {
        Output { id: name.into(), name: name.into(), screen }
    }

    #[test]
    fn the_tv_gets_the_sound() {
        let outputs = [output("MacBook Pro Speakers", false), output("LG TV SSCR2", true), output("AirPods", false)];
        // Fullscreen on the TV: its speakers, found by name.
        assert_eq!(pick(&outputs, "auto", Some("LG TV SSCR2")).unwrap().name, "LG TV SSCR2");
        // A screen named differently: the only screen cable output.
        assert_eq!(pick(&outputs, "auto", Some("Living room")).unwrap().name, "LG TV SSCR2");
        // In a window: the owner's own output stays.
        assert!(pick(&outputs, "auto", None).is_none());
        // A chosen output, whatever the screen.
        assert_eq!(pick(&outputs, "airpods", None).unwrap().name, "AirPods");
        assert!(pick(&outputs, "Gone", Some("LG TV SSCR2")).is_none());
        // Two TVs, the screen's name matches neither: no guess.
        let two = [output("TV A", true), output("TV B", true)];
        assert!(pick(&two, "auto", Some("Monitor")).is_none());
    }

    #[test]
    fn outputs_can_be_listed() {
        // Never fails, even with no sound system (a test machine).
        let _ = outputs();
        let _ = system::default_output();
    }
}
