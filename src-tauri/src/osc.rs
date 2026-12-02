use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use unicode_segmentation::UnicodeSegmentation;

const CHATBOX_LIMIT: usize = 144;

pub fn send_to(
    address: SocketAddrV4,
    translation: &str,
    original: &str,
    include_original: bool,
) -> Result<String, String> {
    let message = chatbox(translation, original, include_original)?;
    let mut packet = b"/chatbox/input\0\0,sTF\0\0\0\0".to_vec();
    packet.extend_from_slice(message.as_bytes());
    packet.resize((packet.len() + 1).next_multiple_of(4), 0);
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    socket
        .send_to(&packet, address)
        .map_err(|e| format!("Could not send to VRChat: {e}"))?;
    Ok(message)
}

/// Shows or hides VRChat's typing bubble above the avatar.
pub fn send_typing(address: SocketAddrV4, typing: bool) -> Result<(), String> {
    let packet: &[u8] = if typing {
        b"/chatbox/typing\0,T\0\0"
    } else {
        b"/chatbox/typing\0,F\0\0"
    };
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    socket
        .send_to(packet, address)
        .map_err(|e| format!("Could not send to VRChat: {e}"))?;
    Ok(())
}

fn single_line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn fit(text: &str, limit: usize) -> String {
    if text.encode_utf16().count() <= limit {
        return text.to_owned();
    }
    let mut used = 1; // Reserve the ellipsis.
    let mut value = String::new();
    for grapheme in text.graphemes(true) {
        used += grapheme.encode_utf16().count();
        if used > limit {
            break;
        }
        value.push_str(grapheme);
    }
    value.push('…');
    value
}

fn chatbox(translation: &str, original: &str, include_original: bool) -> Result<String, String> {
    if translation.len() > 64 * 1024 || original.len() > 64 * 1024 {
        return Err("That phrase is too long to send.".into());
    }
    let translation = single_line(translation);
    if translation.is_empty() {
        return Err("The translation is empty.".into());
    }
    let remaining = CHATBOX_LIMIT.saturating_sub(translation.encode_utf16().count() + 3);
    if include_original && remaining > 0 {
        let original = single_line(original);
        if !original.is_empty() && !original.eq_ignore_ascii_case(&translation) {
            let line = fit(&original, remaining);
            if line != "…" {
                return Ok(format!("{translation}\n({line})"));
            }
        }
    }
    Ok(fit(&translation, CHATBOX_LIMIT))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{SocketAddr, UdpSocket};
    use std::time::Duration;

    #[test]
    fn sends_one_padded_osc_message_to_the_receiver() {
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        receiver
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let address = SocketAddrV4::new(
            std::net::Ipv4Addr::LOCALHOST,
            receiver.local_addr().unwrap().port(),
        );
        assert_eq!(
            send_to(address, "Hello", "สวัสดี", true).unwrap(),
            "Hello\n(สวัสดี)"
        );
        let mut buffer = [0; 512];
        let len = receiver.recv(&mut buffer).unwrap();
        assert_eq!(&buffer[..16], b"/chatbox/input\0\0");
        assert_eq!(&buffer[16..24], b",sTF\0\0\0\0");
        let expected = "Hello\n(สวัสดี)".as_bytes();
        assert_eq!(&buffer[24..24 + expected.len()], expected);
        assert!(buffer[24 + expected.len()..len].iter().all(|b| *b == 0));
        assert_eq!(len % 4, 0);
    }

    #[test]
    fn typing_indicator_is_a_padded_osc_bool() {
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        receiver
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let SocketAddr::V4(address) = receiver.local_addr().unwrap() else {
            unreachable!()
        };
        for (typing, tag) in [(true, b",T\0\0"), (false, b",F\0\0")] {
            send_typing(address, typing).unwrap();
            let mut buffer = [0u8; 64];
            let length = receiver.recv(&mut buffer).unwrap();
            assert_eq!(&buffer[..16], b"/chatbox/typing\0");
            assert_eq!(&buffer[16..length], tag);
        }
    }

    #[test]
    fn single_line_and_duplicate_messages() {
        assert_eq!(chatbox("Hello", "สวัสดี", false).unwrap(), "Hello");
        assert_eq!(chatbox("hello", "Hello", true).unwrap(), "hello");
        assert_eq!(chatbox("A\0B\nC", "", true).unwrap(), "A B C");
        assert!(chatbox(" \n ", "original", true).is_err());
    }

    #[test]
    fn fit_preserves_translation_and_whole_graphemes() {
        let translation = "a".repeat(136);
        assert_eq!(
            chatbox(&translation, "ok👨‍👩‍👧‍👦hello", true).unwrap(),
            format!("{translation}\n(ok…)")
        );
        assert_eq!(
            chatbox(&"x".repeat(143), "original", true).unwrap(),
            "x".repeat(143)
        );
        assert_eq!(
            chatbox(&"😀".repeat(80), "original", true).unwrap(),
            format!("{}…", "😀".repeat(71))
        );
    }
}
