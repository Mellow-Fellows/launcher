// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
pub fn reduced() -> Option<bool> {
    system::reduced()
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};

    pub fn reduced() -> Option<bool> {
        let mut animated: i32 = 1;
        let asked = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animated).cast(), 0) };
        (asked != 0).then_some(animated == 0)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use std::time::Duration;

    use zbus::blocking::{Connection, connection::Builder};
    use zbus::zvariant::{OwnedValue, Value};

    const SETTINGS: [(&str, &str); 3] = [
        ("org.freedesktop.appearance", "reduced-motion"),
        ("org.gnome.desktop.interface", "enable-animations"),
        ("org.kde.kdeglobals.KDE", "AnimationDurationFactor"),
    ];

    pub fn reduced() -> Option<bool> {
        let session = Builder::session().and_then(|b| b.method_timeout(Duration::from_secs(3)).build());
        let bus = session.ok()?;
        for (space, key) in SETTINGS {
            if setting(&bus, space, key).ok()?.is_some_and(|value| less(key, &value)) {
                return Some(true);
            }
        }
        Some(false)
    }

    fn setting(bus: &Connection, space: &str, key: &str) -> zbus::Result<Option<OwnedValue>> {
        let portal = Some("org.freedesktop.portal.Desktop");
        let settings = Some("org.freedesktop.portal.Settings");
        let path = "/org/freedesktop/portal/desktop";
        match bus.call_method(portal, path, settings, "Read", &(space, key)) {
            Ok(answer) => Ok(Some(answer.body().deserialize()?)),
            Err(zbus::Error::MethodError(name, ..)) if name.as_str() == "org.freedesktop.portal.Error.NotFound" => {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    fn less(key: &str, value: &Value) -> bool {
        match (key, inner(value)) {
            ("reduced-motion", Value::U32(wanted)) => *wanted == 1,
            ("enable-animations", Value::Bool(on)) => !on,
            ("AnimationDurationFactor", Value::Str(factor)) => factor.trim().parse() == Ok(0.),
            ("AnimationDurationFactor", Value::F64(factor)) => *factor == 0.,
            _ => false,
        }
    }

    fn inner<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
        match value {
            Value::Value(value) => inner(value),
            value => value,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn each_desktops_setting_is_understood() {
            let [common, gnome, kde] = SETTINGS.map(|(_, key)| key);
            let wrapped = |v: Value<'static>| Value::Value(Box::new(v));
            assert!(less(common, &wrapped(Value::U32(1))));
            assert!(!less(common, &wrapped(Value::U32(0))));
            assert!(less(gnome, &Value::Bool(false)));
            assert!(!less(gnome, &wrapped(Value::Bool(true))));
            for factor in [Value::from("0"), Value::from("0.0"), Value::F64(0.)] {
                assert!(less(kde, &wrapped(factor)));
            }
            assert!(!less(kde, &Value::from("0.5")), "faster, not none");
            assert!(!less(common, &Value::from("1")), "an answer we don't know");
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    pub fn reduced() -> Option<bool> {
        None
    }
}
