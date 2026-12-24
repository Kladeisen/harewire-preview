//! Who may talk to the app. Any page in any browser can send requests to a port on this PC, so a request has to come from our own
//! page and has to carry the key that only a window with a ticket gets.

use super::http::{Head, No};
use super::lock;
use std::{collections::VecDeque, hint::black_box, sync::Mutex};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

/// Tickets that nobody used. A new one drives out the oldest.
const MOST_TICKETS: usize = 8;

/// 256 bits from Windows' own source, in hex.
pub fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    let (own, length) = (std::ptr::null_mut(), bytes.len() as u32);
    match unsafe { BCryptGenRandom(own, bytes.as_mut_ptr(), length, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } {
        0 => Ok(bytes.iter().map(|b| format!("{b:02x}")).collect()),
        status => Err(format!("Windows gave no random numbers (status {status:#x}), so the app cannot be safe")),
    }
}

/// Compared to the end, so the time it takes does not say how much of it was right.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && black_box(a.bytes().zip(b.bytes()).fold(0, |all, (a, b)| black_box(all | (a ^ b)))) == 0
}

pub struct Door {
    /// What `Host` has to be.
    host: String,
    key: String,
    tickets: Mutex<VecDeque<String>>,
}

impl Door {
    pub fn new(port: u16) -> Result<Door, String> {
        // Browsers leave out the port that everybody knows.
        let host = if port == 80 { "127.0.0.1".into() } else { format!("127.0.0.1:{port}") };
        Ok(Door { host, key: random()?, tickets: Mutex::default() })
    }

    /// An address that lets one window in, once. What is behind `#` is not sent to anybody by itself.
    pub fn address(&self) -> Result<String, String> {
        let ticket = random()?;
        let mut tickets = lock(&self.tickets);
        tickets.push_back(ticket.clone());
        if tickets.len() > MOST_TICKETS {
            tickets.pop_front();
        }
        Ok(format!("http://{}/#{ticket}", self.host))
    }

    /// The key for a ticket. The ticket is used up by that.
    pub fn enter(&self, ticket: &str) -> Result<&str, No> {
        let mut tickets = lock(&self.tickets);
        let before = tickets.len();
        tickets.retain(|t| !same(t, ticket));
        match tickets.len() < before {
            true => Ok(&self.key),
            false => Err(No::new(
                401,
                "this address was used before, or is not from this Harewire. Press Enter in Harewire's terminal for a new window",
            )),
        }
    }

    /// Is this request for us, and from no other page?
    pub fn right_place(&self, head: &Head) -> Result<(), No> {
        // Another name for this PC in there is how a foreign page makes a browser believe that we belong to it.
        if head.header("host") != Some(&self.host) {
            return Err(No::new(421, "this is not the address of the app"));
        }
        match head.header("origin") {
            Some(origin) if origin.strip_prefix("http://") != Some(&self.host) => {
                Err(No::new(403, "another page may not use the app"))
            }
            _ => Ok(()),
        }
    }

    pub fn has_key(&self, head: &Head) -> Result<(), No> {
        let key = head.header("authorization").and_then(|v| v.strip_prefix("Bearer "));
        match key.is_some_and(|key| same(key, &self.key)) {
            true => Ok(()),
            false => Err(No::new(
                401,
                "this window has no key, or one from before. Press Enter in Harewire's terminal for a new window",
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_works_once_and_the_oldest_one_goes_first() {
        let door = Door::new(1234).unwrap();
        let ticket = || door.address().unwrap().strip_prefix("http://127.0.0.1:1234/#").unwrap().to_string();
        let (first, second) = (ticket(), ticket());
        assert_eq!(first.len(), 64);
        assert_ne!(first, second);
        for bad in ["", &first[1..], &format!("{first}0"), &first.to_uppercase(), &door.key] {
            assert_eq!(door.enter(bad).unwrap_err().status, 401, "{bad}");
        }
        assert_eq!(door.enter(&second).unwrap(), door.key);
        assert_eq!(door.enter(&second).unwrap_err().status, 401);
        for _ in 0..MOST_TICKETS {
            ticket();
        }
        assert_eq!(door.enter(&first).unwrap_err().status, 401);
    }
}
