use std::{
    process::Command as ProcessCommand,
    sync::{mpsc, LazyLock},
    thread,
};

fn notify_dbus(title: &str, body: &str) -> bool {
    zruntime::block_on(async {
        use std::collections::HashMap;
        use zbus::wire::Variant;

        let Ok(connection) = crate::SESSION_BUS.as_ref() else {
            return false;
        };
        let Ok(proxy) = zbus::Proxy::new(
            connection,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )
        .await
        else {
            return false;
        };
        let actions: Vec<&str> = Vec::new();
        let hints: HashMap<&str, Variant<'_>> = HashMap::new();
        let call: Result<u32, _> = proxy
            .call(
                "Notify",
                &(
                    "GSP 370 Tray",
                    0u32,
                    "gsp370-tray",
                    title,
                    body,
                    actions,
                    hints,
                    -1i32,
                ),
            )
            .await;
        call.is_ok()
    })
}

pub(crate) fn notify(title: &str, body: &str) {
    // One lazy worker keeps both D-Bus and notify-send off the serial loop.
    // Bound the backlog if the desktop stops accepting notifications.
    static QUEUE: LazyLock<mpsc::SyncSender<(String, String)>> = LazyLock::new(|| {
        let (tx, rx) = mpsc::sync_channel::<(String, String)>(8);
        thread::spawn(move || {
            for (title, body) in rx {
                deliver(&title, &body);
            }
        });
        tx
    });
    if QUEUE.try_send((title.into(), body.into())).is_err() {
        eprintln!("gsp370-tray: notification queue unavailable: {title}");
    }
}

fn deliver(title: &str, body: &str) {
    if notify_dbus(title, body) {
        return;
    }
    let _ = ProcessCommand::new("notify-send")
        .args([
            "-a",
            "GSP 370 Tray",
            "-i",
            "gsp370-tray",
            "-u",
            "normal",
            title,
            body,
        ])
        .status();
}

pub(crate) fn reset_low_notifications(
    thresholds: &[u8],
    battery: u8,
    previous: Option<u8>,
    low_notified: &mut u8,
) {
    if battery > thresholds[0].saturating_add(5)
        || previous.is_some_and(|last| battery > last.saturating_add(2))
    {
        *low_notified = 0;
    }
}

pub(crate) fn take_low_notification(
    thresholds: &[u8],
    battery: u8,
    low_notified: &mut u8,
) -> Option<u8> {
    let mut urgent = None;
    for (index, &threshold) in thresholds.iter().enumerate() {
        let bit = 1 << index;
        if battery <= threshold && *low_notified & bit == 0 {
            *low_notified |= bit;
            urgent = Some(threshold);
        }
    }
    urgent
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn low_battery_notifications_are_edge_triggered_and_reset() {
        let mut bits = 0u8;
        reset_low_notifications(&[20, 10, 5], 50, None, &mut bits);
        assert_eq!(bits, 0);
        assert_eq!(take_low_notification(&[20, 10, 5], 25, &mut bits), None);
        assert_eq!(take_low_notification(&[20, 10, 5], 19, &mut bits), Some(20));
        assert_eq!(bits, 1);
        assert_eq!(take_low_notification(&[20, 10, 5], 19, &mut bits), None);
        assert_eq!(take_low_notification(&[20, 10, 5], 9, &mut bits), Some(10));
        assert_eq!(bits, 3);
        assert_eq!(take_low_notification(&[20, 10, 5], 4, &mut bits), Some(5));
        assert_eq!(bits, 7);
        assert_eq!(take_low_notification(&[20, 10, 5], 4, &mut bits), None);

        reset_low_notifications(&[20, 10, 5], 30, Some(4), &mut bits);
        assert_eq!(bits, 0);
        assert_eq!(take_low_notification(&[20, 10, 5], 19, &mut bits), Some(20));

        reset_low_notifications(&[20, 10, 5], 22, Some(20), &mut bits);
        assert_eq!(bits, 1);
        reset_low_notifications(&[20, 10, 5], 23, Some(20), &mut bits);
        assert_eq!(bits, 0);
    }

    #[test]
    fn starts_critical() {
        let mut bits = 0;
        assert_eq!(take_low_notification(&[20, 10, 5], 4, &mut bits), Some(5));
        assert_eq!(take_low_notification(&[20, 10, 5], 4, &mut bits), None);
        assert_eq!(take_low_notification(&[40, 15], 12, &mut 0), Some(15));
    }
}
