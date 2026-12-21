//! SSDP discovery of UPnP AV MediaRenderers (LG webOS TVs advertise one).

use std::collections::BTreeSet;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use crate::http;
use crate::xml;

pub const SSDP_ADDR: &str = "239.255.255.250:1900";
pub const MEDIA_RENDERER: &str = "urn:schemas-upnp-org:device:MediaRenderer:1";
pub const AV_TRANSPORT: &str = "urn:schemas-upnp-org:service:AVTransport:1";
pub const RENDERING_CONTROL: &str = "urn:schemas-upnp-org:service:RenderingControl:1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub manufacturer: String,
    pub model: String,
    pub udn: String,
    pub location: String,
    pub av_transport: String,
    pub rendering_control: String,
}

impl Device {
    pub fn is_lg(&self) -> bool {
        let all = format!("{} {} {}", self.name, self.manufacturer, self.model).to_lowercase();
        all.contains("lg") || all.contains("webos")
    }

    pub fn short_name(&self) -> &str {
        self.name
            .strip_prefix("[LG] webOS TV ")
            .or_else(|| self.name.strip_prefix("[LG] webOS TV"))
            .unwrap_or(&self.name)
    }
}

/// Parse a UPnP device description XML document into the fields the caster
/// needs. Relative service URLs are resolved against `location`.
pub fn parse_description(location: &str, description: &str) -> Device {
    let name = xml::tag_value(description, "friendlyName").unwrap_or_else(|| "UPnP TV".into());
    let manufacturer = xml::tag_value(description, "manufacturer").unwrap_or_default();
    let model = xml::tag_value(description, "modelName").unwrap_or_default();
    let udn = xml::tag_value(description, "UDN").unwrap_or_default();
    let mut av_transport = String::new();
    let mut rendering_control = String::new();
    for service in xml::blocks(description, "service") {
        let kind = xml::tag_value(service, "serviceType").unwrap_or_default();
        let control = xml::tag_value(service, "controlURL").unwrap_or_default();
        if control.is_empty() {
            continue;
        }
        if kind == AV_TRANSPORT || kind.contains(":AVTransport:") {
            av_transport = http::resolve_url(location, &control).unwrap_or(control);
        } else if kind == RENDERING_CONTROL || kind.contains(":RenderingControl:") {
            rendering_control = http::resolve_url(location, &control).unwrap_or(control);
        }
    }
    Device {
        name,
        manufacturer,
        model,
        udn,
        location: location.to_string(),
        av_transport,
        rendering_control,
    }
}

pub fn describe(location: &str, timeout: Duration) -> http::Result<Device> {
    let response = http::get(location, timeout)?;
    if response.status != 200 {
        return Err(format!(
            "device description at {location} returned HTTP {}",
            response.status
        ));
    }
    Ok(parse_description(location, &response.text()))
}

fn parse_headers(response: &str) -> Option<String> {
    for line in response.lines().skip(1) {
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("location")
        {
            return Some(value.trim().to_string());
        }
    }
    None
}

fn m_search(extra: Option<&str>) -> Vec<u8> {
    let mut msg = String::from(
        "M-SEARCH * HTTP/1.1\r\n\
         HOST: 239.255.255.250:1900\r\n\
         MAN: \"ssdp:discover\"\r\n\
         MX: 2\r\n",
    );
    match extra {
        Some(st) => {
            msg.push_str("ST: ");
            msg.push_str(st);
            msg.push_str("\r\n");
        }
        None => msg.push_str("ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n"),
    }
    msg.push_str("USER-AGENT: Linux/1.0 UPnP/1.1 Hayato-Streaming/0.1\r\n\r\n");
    msg.into_bytes()
}

/// Discover MediaRenderers on the LAN. `timeout` bounds the SSDP wait; each
/// candidate's description is fetched with a shorter deadline.
pub fn discover(timeout: Duration) -> http::Result<Vec<Device>> {
    let mut devices = Vec::new();
    discover_into(timeout, |device| devices.push(device))?;
    devices.sort_by(|a, b| b.is_lg().cmp(&a.is_lg()).then_with(|| a.name.cmp(&b.name)));
    Ok(devices)
}

/// The streaming variant: each device is handed to `on_device` as soon as its
/// description is read, so the TV list fills in while the scan is still open.
pub fn discover_into(timeout: Duration, mut on_device: impl FnMut(Device)) -> http::Result<()> {
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("bind SSDP socket: {e}"))?;
    let _ = socket.set_multicast_ttl_v4(2);
    let target: SocketAddr = SSDP_ADDR
        .parse()
        .map_err(|_| "bad SSDP multicast address".to_string())?;
    socket
        .send_to(&m_search(None), target)
        .map_err(|e| format!("send SSDP search: {e}"))?;

    let deadline = Instant::now() + timeout;
    const MAX_LOCATIONS: usize = 32;
    let mut locations = BTreeSet::new();
    let mut seen_udns = BTreeSet::new();
    let mut buffer = [0u8; 4096];
    let mut last_resend = Instant::now();
    while Instant::now() < deadline {
        if last_resend.elapsed() >= Duration::from_millis(700) {
            let _ = socket.send_to(&m_search(None), target);
            last_resend = Instant::now();
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        let _ = socket.set_read_timeout(Some(
            remaining
                .min(Duration::from_millis(250))
                .max(Duration::from_millis(1)),
        ));
        match socket.recv_from(&mut buffer) {
            Ok((len, src)) => {
                let text = String::from_utf8_lossy(&buffer[..len]);
                if locations.len() < MAX_LOCATIONS
                    && let Some(location) = parse_headers(&text)
                    && is_valid_lan_location(&location, src.ip())
                    && locations.insert(location.clone())
                {
                    let desc_timeout = deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_secs(1))
                        .max(Duration::from_millis(1));
                    if let Ok(device) = describe(&location, desc_timeout)
                        && !device.av_transport.is_empty()
                    {
                        let key = if device.udn.is_empty() {
                            device.location.clone()
                        } else {
                            device.udn.clone()
                        };
                        if seen_udns.insert(key) {
                            on_device(device);
                        }
                    }
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(err) => return Err(format!("SSDP receive: {err}")),
        }
    }
    Ok(())
}

fn is_valid_lan_location(location: &str, src_ip: std::net::IpAddr) -> bool {
    let Ok(parsed) = http::parse_url(location) else {
        return false;
    };
    let host = parsed
        .host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(&parsed.host);
    let Ok(loc_ip) = host.parse::<std::net::IpAddr>() else {
        return false;
    };
    if loc_ip.is_loopback() || loc_ip.is_unspecified() {
        return false;
    }
    loc_ip == src_ip
}

#[cfg(test)]
mod tests {
    use super::*;

    const LG_DESCRIPTION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <device>
    <deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
    <friendlyName>[LG] webOS TV UP7700PSB</friendlyName>
    <manufacturer>LG Electronics.</manufacturer>
    <modelName>LG TV</modelName>
    <UDN>uuid:2b077802-4c76-333f-f4a4-3127ea4cfc31</UDN>
    <serviceList>
      <service>
        <serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
        <controlURL>/AVTransport/2b077802-4c76-333f-f4a4-3127ea4cfc31/control.xml</controlURL>
      </service>
      <service>
        <serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType>
        <controlURL>/RenderingControl/2b077802-4c76-333f-f4a4-3127ea4cfc31/control.xml</controlURL>
      </service>
    </serviceList>
  </device>
</root>"#;

    #[test]
    fn parses_a_real_lg_webos_description() {
        let device = parse_description("http://192.168.100.13:1503/", LG_DESCRIPTION);
        assert_eq!(device.name, "[LG] webOS TV UP7700PSB");
        assert_eq!(device.short_name(), "UP7700PSB");
        assert_eq!(device.model, "LG TV");
        assert_eq!(device.manufacturer, "LG Electronics.");
        assert!(device.is_lg());
        assert_eq!(
            device.av_transport,
            "http://192.168.100.13:1503/AVTransport/2b077802-4c76-333f-f4a4-3127ea4cfc31/control.xml"
        );
        assert!(device.rendering_control.contains("/RenderingControl/"));
    }

    #[test]
    fn extracts_location_from_ssdp_response() {
        let response = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nLocation: http://192.168.1.5:9000/desc.xml\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";
        assert_eq!(
            parse_headers(response).as_deref(),
            Some("http://192.168.1.5:9000/desc.xml")
        );
    }

    #[test]
    fn search_message_asks_for_media_renderers() {
        let msg = String::from_utf8(m_search(None)).unwrap();
        assert!(msg.contains("ST: urn:schemas-upnp-org:device:MediaRenderer:1"));
        assert!(msg.contains("HOST: 239.255.255.250:1900"));
    }
}
