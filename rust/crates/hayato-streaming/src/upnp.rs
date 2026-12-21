//! UPnP AVTransport and RenderingControl SOAP calls for DLNA push.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::http;
use crate::ssdp::{AV_TRANSPORT, Device, RENDERING_CONTROL};
use crate::xml;

const SOAP_TIMEOUT: Duration = Duration::from_secs(4);
pub const DEFAULT_DLNA_FEATURES: &str =
    "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportInfo {
    pub state: String,
    pub status: String,
    pub speed: String,
}

impl TransportInfo {
    pub fn is_playing(&self) -> bool {
        self.state == "PLAYING"
    }

    pub fn is_paused(&self) -> bool {
        self.state == "PAUSED_PLAYBACK" || self.state == "PAUSED_RECORDING"
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PositionInfo {
    pub rel_time_secs: Option<u64>,
    pub duration_secs: Option<u64>,
    pub track_uri: String,
}

fn soap_envelope(service: &str, action: &str, args: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for &(name, value) in args {
        body.push('<');
        body.push_str(name);
        body.push('>');
        body.push_str(&xml::escape(value));
        body.push_str("</");
        body.push_str(name);
        body.push('>');
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
         <s:Body><u:{action} xmlns:u=\"{service}\">{body}</u:{action}></s:Body></s:Envelope>"
    )
}

/// Invoke one UPnP action and return its response fields by local tag name.
pub fn call(
    control_url: &str,
    service: &str,
    action: &str,
    args: &[(&str, &str)],
) -> http::Result<BTreeMap<String, String>> {
    call_with_timeout(control_url, service, action, args, SOAP_TIMEOUT)
}

pub fn call_with_timeout(
    control_url: &str,
    service: &str,
    action: &str,
    args: &[(&str, &str)],
    timeout: Duration,
) -> http::Result<BTreeMap<String, String>> {
    call_inner(control_url, service, action, args, timeout, None)
}

/// Invoke one UPnP action while the TV may hold its reply until the person
/// accepts the connection prompt on screen.
pub fn call_waiting(
    control_url: &str,
    service: &str,
    action: &str,
    args: &[(&str, &str)],
    wait: &http::Wait<'_>,
) -> http::Result<BTreeMap<String, String>> {
    call_inner(
        control_url,
        service,
        action,
        args,
        Duration::from_secs(5),
        Some(wait),
    )
}

fn call_inner(
    control_url: &str,
    service: &str,
    action: &str,
    args: &[(&str, &str)],
    timeout: Duration,
    wait: Option<&http::Wait<'_>>,
) -> http::Result<BTreeMap<String, String>> {
    if control_url.is_empty() {
        return Err(format!("TV does not expose {service}"));
    }
    let envelope = soap_envelope(service, action, args);
    let soap_action = format!("\"{service}#{action}\"");
    let headers = [
        ("Content-Type", "text/xml; charset=\"utf-8\""),
        ("SOAPACTION", soap_action.as_str()),
    ];
    let response = match wait {
        Some(wait) => http::request_waiting(
            "POST",
            control_url,
            &headers,
            Some(envelope.as_bytes()),
            wait,
        )?,
        None => http::request(
            "POST",
            control_url,
            &headers,
            Some(envelope.as_bytes()),
            timeout,
        )?,
    };
    let text = response.text();
    if response.status != 200 {
        let tags = xml::leaf_tags(&text);
        let code = tags
            .get("errorCode")
            .cloned()
            .unwrap_or_else(|| response.status.to_string());
        let description = tags
            .get("errorDescription")
            .cloned()
            .unwrap_or_else(|| "UPnP action failed".to_string());
        return Err(format!("{action}: UPnP error {code} ({description})"));
    }
    Ok(xml::leaf_tags(&text))
}

pub fn dlna_metadata(title: &str, url: &str, mime: &str, features: &str) -> String {
    dlna_metadata_with_sub(title, url, mime, features, None)
}

pub fn dlna_metadata_with_sub(
    title: &str,
    url: &str,
    mime: &str,
    features: &str,
    sub_url: Option<&str>,
) -> String {
    let protocol_info = if features.is_empty() {
        format!("http-get:*:{mime}:*")
    } else {
        format!("http-get:*:{mime}:{features}")
    };
    let (sec_ns, sub_tags) = match sub_url {
        Some(sub) => {
            let escaped = xml::escape(sub);
            (
                " xmlns:sec=\"http://www.sec.co.kr/\"",
                format!(
                    "<res protocolInfo=\"http-get:*:text/srt:*\">{escaped}</res>\
                     <sec:CaptionInfoEx sec:type=\"srt\">{escaped}</sec:CaptionInfoEx>"
                ),
            )
        }
        None => ("", String::new()),
    };
    format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
         xmlns:dlna=\"urn:schemas-dlna-org:metadata-1-0/\"{sec_ns}>\
         <item id=\"0\" parentID=\"-1\" restricted=\"1\">\
         <dc:title>{title}</dc:title>\
         <upnp:class>object.item.videoItem</upnp:class>\
         <res protocolInfo=\"{protocol_info}\">{url}</res>\
         {sub_tags}\
         </item></DIDL-Lite>",
        title = xml::escape(title),
        protocol_info = xml::escape(&protocol_info),
        url = xml::escape(url),
    )
}

pub fn set_uri(
    device: &Device,
    url: &str,
    title: &str,
    mime: &str,
    features: &str,
) -> http::Result<()> {
    let metadata = dlna_metadata(title, url, mime, features);
    call(
        &device.av_transport,
        AV_TRANSPORT,
        "SetAVTransportURI",
        &[
            ("InstanceID", "0"),
            ("CurrentURI", url),
            ("CurrentURIMetaData", &metadata),
        ],
    )?;
    Ok(())
}

pub fn set_uri_waiting(
    device: &Device,
    url: &str,
    title: &str,
    mime: &str,
    features: &str,
    wait: &http::Wait<'_>,
) -> http::Result<()> {
    set_uri_waiting_with_sub(device, url, title, mime, features, None, wait)
}

pub fn set_uri_waiting_with_sub(
    device: &Device,
    url: &str,
    title: &str,
    mime: &str,
    features: &str,
    sub_url: Option<&str>,
    wait: &http::Wait<'_>,
) -> http::Result<()> {
    let metadata = dlna_metadata_with_sub(title, url, mime, features, sub_url);
    call_waiting(
        &device.av_transport,
        AV_TRANSPORT,
        "SetAVTransportURI",
        &[
            ("InstanceID", "0"),
            ("CurrentURI", url),
            ("CurrentURIMetaData", &metadata),
        ],
        wait,
    )?;
    Ok(())
}

pub fn play(device: &Device) -> http::Result<()> {
    call(
        &device.av_transport,
        AV_TRANSPORT,
        "Play",
        &[("InstanceID", "0"), ("Speed", "1")],
    )?;
    Ok(())
}

pub fn play_waiting(device: &Device, wait: &http::Wait<'_>) -> http::Result<()> {
    call_waiting(
        &device.av_transport,
        AV_TRANSPORT,
        "Play",
        &[("InstanceID", "0"), ("Speed", "1")],
        wait,
    )?;
    Ok(())
}

pub fn pause(device: &Device) -> http::Result<()> {
    call(
        &device.av_transport,
        AV_TRANSPORT,
        "Pause",
        &[("InstanceID", "0")],
    )?;
    Ok(())
}

pub fn stop(device: &Device) -> http::Result<()> {
    call(
        &device.av_transport,
        AV_TRANSPORT,
        "Stop",
        &[("InstanceID", "0")],
    )?;
    Ok(())
}

/// Teardown's bounded Stop: at most `timeout` (1500 ms) and errors ignored.
pub fn stop_quick(device: &Device) -> http::Result<()> {
    if device.av_transport.is_empty() {
        return Ok(());
    }
    call_with_timeout(
        &device.av_transport,
        AV_TRANSPORT,
        "Stop",
        &[("InstanceID", "0")],
        Duration::from_millis(1500),
    )?;
    Ok(())
}

pub fn seek(device: &Device, seconds: u64) -> http::Result<()> {
    let target = format_time(seconds);
    call(
        &device.av_transport,
        AV_TRANSPORT,
        "Seek",
        &[
            ("InstanceID", "0"),
            ("Unit", "REL_TIME"),
            ("Target", &target),
        ],
    )?;
    Ok(())
}

pub fn transport_info(device: &Device) -> http::Result<TransportInfo> {
    let tags = call(
        &device.av_transport,
        AV_TRANSPORT,
        "GetTransportInfo",
        &[("InstanceID", "0")],
    )?;
    Ok(TransportInfo {
        state: tags
            .get("CurrentTransportState")
            .cloned()
            .unwrap_or_else(|| "UNKNOWN".into()),
        status: tags
            .get("CurrentTransportStatus")
            .cloned()
            .unwrap_or_default(),
        speed: tags.get("CurrentSpeed").cloned().unwrap_or_default(),
    })
}

pub fn position_info(device: &Device) -> http::Result<PositionInfo> {
    let tags = call(
        &device.av_transport,
        AV_TRANSPORT,
        "GetPositionInfo",
        &[("InstanceID", "0")],
    )?;
    Ok(PositionInfo {
        rel_time_secs: tags.get("RelTime").and_then(|t| parse_time(t)),
        duration_secs: tags.get("TrackDuration").and_then(|t| parse_time(t)),
        track_uri: tags.get("TrackURI").cloned().unwrap_or_default(),
    })
}

pub fn get_volume(device: &Device) -> http::Result<u32> {
    let tags = call(
        &device.rendering_control,
        RENDERING_CONTROL,
        "GetVolume",
        &[("InstanceID", "0"), ("Channel", "Master")],
    )?;
    Ok(tags
        .get("CurrentVolume")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0))
}

pub fn set_volume(device: &Device, volume: u32) -> http::Result<()> {
    let volume = volume.min(100).to_string();
    call(
        &device.rendering_control,
        RENDERING_CONTROL,
        "SetVolume",
        &[
            ("InstanceID", "0"),
            ("Channel", "Master"),
            ("DesiredVolume", &volume),
        ],
    )?;
    Ok(())
}

pub fn get_mute(device: &Device) -> http::Result<bool> {
    let tags = call(
        &device.rendering_control,
        RENDERING_CONTROL,
        "GetMute",
        &[("InstanceID", "0"), ("Channel", "Master")],
    )?;
    Ok(matches!(
        tags.get("CurrentMute").map(String::as_str),
        Some("1") | Some("true")
    ))
}

pub fn set_mute(device: &Device, muted: bool) -> http::Result<()> {
    call(
        &device.rendering_control,
        RENDERING_CONTROL,
        "SetMute",
        &[
            ("InstanceID", "0"),
            ("Channel", "Master"),
            ("DesiredMute", if muted { "1" } else { "0" }),
        ],
    )?;
    Ok(())
}

pub fn format_time(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

pub fn parse_time(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h = parts[0].parse::<u64>().ok()?;
    let m = parts[1].parse::<u64>().ok()?;
    let s = parts[2].split('.').next()?.parse::<u64>().ok()?;
    h.checked_mul(3600)?
        .checked_add(m.checked_mul(60)?)?
        .checked_add(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_escaped_didl_lite_metadata_with_subtitle() {
        let xml = dlna_metadata_with_sub(
            "Demo & More",
            "http://192.0.2.1:8080/s/tok/demo.mp4",
            "video/mp4",
            DEFAULT_DLNA_FEATURES,
            Some("http://192.0.2.1:8080/s/tok/sub-1.srt"),
        );
        assert!(xml.contains("xmlns:sec=\"http://www.sec.co.kr/\""));
        assert!(xml.contains("http-get:*:text/srt:*"));
        assert!(xml.contains("<sec:CaptionInfoEx sec:type=\"srt\">http://192.0.2.1:8080/s/tok/sub-1.srt</sec:CaptionInfoEx>"));
        assert!(xml.contains("Demo &amp; More"));
    }

    #[test]
    fn builds_escaped_didl_lite_metadata() {
        let metadata = dlna_metadata(
            "Tom & Jerry <HD>",
            "http://192.168.1.2:8080/s/abc?x=1&y=2",
            "video/mp4",
            DEFAULT_DLNA_FEATURES,
        );
        assert!(metadata.contains("<dc:title>Tom &amp; Jerry &lt;HD&gt;</dc:title>"));
        assert!(metadata.contains("x=1&amp;y=2"));
        assert!(metadata.contains("http-get:*:video/mp4:DLNA.ORG_OP=01"));
        assert!(metadata.contains("object.item.videoItem"));
    }

    #[test]
    fn soap_envelope_escapes_metadata_a_second_time() {
        let metadata = dlna_metadata("A & B", "http://h/x", "video/mp4", "DLNA.ORG_OP=01");
        let envelope = soap_envelope(
            AV_TRANSPORT,
            "SetAVTransportURI",
            &[
                ("InstanceID", "0"),
                ("CurrentURI", "http://h/x"),
                ("CurrentURIMetaData", &metadata),
            ],
        );
        assert!(envelope.contains("<CurrentURIMetaData>&lt;DIDL-Lite"));
        assert!(envelope.contains("A &amp;amp; B"));
        assert!(envelope.contains("SetAVTransportURI"));
    }

    #[test]
    fn parses_transport_and_position_fixtures() {
        let xml = "<s:Envelope><s:Body><u:GetTransportInfoResponse><CurrentTransportState>PLAYING</CurrentTransportState><CurrentTransportStatus>OK</CurrentTransportStatus><CurrentSpeed>1</CurrentSpeed></u:GetTransportInfoResponse></s:Body></s:Envelope>";
        let tags = xml::leaf_tags(xml);
        assert_eq!(tags.get("CurrentTransportState").unwrap(), "PLAYING");
        assert_eq!(parse_time("00:01:05"), Some(65));
        assert_eq!(parse_time("01:02:03.500"), Some(3723));
        assert_eq!(parse_time("NOT_IMPLEMENTED"), None);
        assert_eq!(format_time(3723), "01:02:03");
    }
}
