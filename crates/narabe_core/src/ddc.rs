//! The messages of DDC/CI, with which a computer controls an external display.
//!
//! The messages follow the standard VESA Display Data Channel Command Interface
//! 1.1. The app sends them over the I2C bus of the display cable.

/// The I2C address of the display, without the bit for the direction.
pub const DISPLAY_ADDRESS: u8 = 0x37;
/// The address of the computer. It is the first byte that the app sends.
pub const HOST_ADDRESS: u8 = 0x51;
/// The code of the brightness.
pub const BRIGHTNESS: u8 = 0x10;
/// The number of bytes in the reply to a request for a value.
pub const REPLY_LENGTH: usize = 11;

/// The first byte of each message to the display: the address and the direction.
/// The hardware sends the byte, but the checksum contains it.
const WRITE_ADDRESS: u8 = DISPLAY_ADDRESS << 1;
/// The address that replaces [`HOST_ADDRESS`] in the checksum of a reply.
const REPLY_CHECKSUM_ADDRESS: u8 = 0x50;
/// The flag in the byte that contains the length of the rest of a message.
const LENGTH_FLAG: u8 = 0x80;
/// The operation that requests a value.
const REQUEST: u8 = 0x01;
/// The operation in the reply to a request.
const REPLY: u8 = 0x02;
/// The operation that changes a value.
const CHANGE: u8 = 0x03;
/// The result in a reply if the display supports the code.
const SUPPORTED: u8 = 0x00;

/// A value of the display, for example the brightness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value {
    /// The current value.
    pub current: u16,
    /// The largest possible value.
    pub maximum: u16,
}

/// Returns the message that requests a value, without the address of the
/// computer. The message ends with its checksum.
pub fn request(code: u8) -> Vec<u8> {
    message(&[REQUEST, code])
}

/// Returns the message that changes a value, without the address of the computer.
/// The message ends with its checksum.
pub fn change(code: u8, value: u16) -> Vec<u8> {
    let [high, low] = value.to_be_bytes();
    message(&[CHANGE, code, high, low])
}

fn message(content: &[u8]) -> Vec<u8> {
    let mut message = vec![LENGTH_FLAG | content.len() as u8];
    message.extend(content);
    message.push(checksum(WRITE_ADDRESS ^ HOST_ADDRESS, &message));
    message
}

fn checksum(start: u8, bytes: &[u8]) -> u8 {
    bytes.iter().fold(start, |sum, byte| sum ^ byte)
}

/// Reads the reply to [`request`].
///
/// Returns `None` if the checksum is wrong, if the display does not support the
/// code, or if the reply belongs to another code.
pub fn read_reply(code: u8, reply: &[u8]) -> Option<Value> {
    const CONTENT_LENGTH: u8 = 8;
    let reply: &[u8; REPLY_LENGTH] = reply.first_chunk()?;
    let [content @ .., sum] = reply;
    if checksum(REPLY_CHECKSUM_ADDRESS, content) != *sum {
        return None;
    }
    // The type of the value has no meaning for the app.
    let [
        address,
        length,
        operation,
        result,
        reply_code,
        _,
        maximum @ ..,
        current_high,
        current_low,
    ] = *content;
    let is_answer = [address, length, operation, result, reply_code]
        == [
            WRITE_ADDRESS,
            LENGTH_FLAG | CONTENT_LENGTH,
            REPLY,
            SUPPORTED,
            code,
        ];
    is_answer.then(|| Value {
        current: u16::from_be_bytes([current_high, current_low]),
        maximum: u16::from_be_bytes(maximum),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A display reports the brightness 50 of 100.
    const ANSWER: [u8; REPLY_LENGTH] = [
        0x6E, 0x88, 0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x32, 0xF2,
    ];

    /// Replaces one byte of the answer and corrects the checksum.
    fn answer_with(index: usize, byte: u8) -> [u8; REPLY_LENGTH] {
        let mut answer = ANSWER;
        answer[REPLY_LENGTH - 1] ^= answer[index] ^ byte;
        answer[index] = byte;
        answer
    }

    #[test]
    fn messages_follow_the_standard() {
        // The complete messages on the cable are 6E 51 82 01 10 AC and
        // 6E 51 84 03 10 00 32 9A.
        assert_eq!(request(BRIGHTNESS), [0x82, 0x01, 0x10, 0xAC]);
        assert_eq!(change(BRIGHTNESS, 50), [0x84, 0x03, 0x10, 0x00, 0x32, 0x9A]);
        assert_eq!(change(BRIGHTNESS, 0x0102)[3..5], [0x01, 0x02]);
    }

    #[test]
    fn a_reply_contains_the_value() {
        let value = Value {
            current: 50,
            maximum: 100,
        };
        assert_eq!(read_reply(BRIGHTNESS, &ANSWER), Some(value));
        // A bus returns further bytes if the buffer is longer than the reply.
        let long: Vec<u8> = ANSWER.into_iter().chain([0xFF]).collect();
        assert_eq!(read_reply(BRIGHTNESS, &long), Some(value));
        let large = read_reply(BRIGHTNESS, &answer_with(6, 0x01));
        assert_eq!(large.map(|value| value.maximum), Some(0x0164));
    }

    #[test]
    fn a_wrong_reply_has_no_value() {
        const CONTRAST: u8 = 0x12;
        const UNSUPPORTED: u8 = 0x01;
        let mut damaged = ANSWER;
        damaged[9] = 0x33;
        assert_eq!(read_reply(BRIGHTNESS, &damaged), None);
        assert_eq!(read_reply(BRIGHTNESS, &answer_with(3, UNSUPPORTED)), None);
        assert_eq!(read_reply(BRIGHTNESS, &answer_with(4, CONTRAST)), None);
        assert_eq!(read_reply(CONTRAST, &ANSWER), None);
        // The display repeats its last message, or sends an empty message.
        assert_eq!(read_reply(BRIGHTNESS, &answer_with(2, CHANGE)), None);
        assert_eq!(read_reply(BRIGHTNESS, &answer_with(1, LENGTH_FLAG)), None);
        assert_eq!(read_reply(BRIGHTNESS, &ANSWER[..REPLY_LENGTH - 1]), None);
        assert_eq!(read_reply(BRIGHTNESS, &[]), None);
        assert_eq!(read_reply(BRIGHTNESS, &[0; REPLY_LENGTH]), None);
    }
}
