#![no_std]
#![no_main]
// mem::forget is generally not safe to do with esp_hal types, especially those holding buffers for the duration of a data transfer
#![deny(clippy::mem_forget)]
// #![warn(clippy::large_stack_frames)]

extern crate alloc;

use core::net::Ipv4Addr;
use defmt::{info, warn};
use embassy_executor::Spawner;
use embassy_net::tcp::TcpSocket;
use embassy_net::{IpEndpoint, Ipv4Cidr};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::once_lock::OnceLock;
use embassy_time::{Delay, Duration, Instant, Ticker, Timer, WithTimeout};
use embedded_tls::{TlsConfig, TlsConnection, TlsContext};
use embedded_tls_hardware::esp_hal::HwAes128GcmSha256;
use esp_alloc as _;
use esp_backtrace as _;
use esp_hal::gpio::{Input, Level, Output};
use esp_hal::i2c::master::I2c;
use esp_hal::interrupt::software::SoftwareInterruptControl;
use esp_hal::rng::{Rng, Trng};
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use esp_hal::tsens::TemperatureSensor;
use esp_println as _; // as backend for defmt
use esp_radio::ble::controller::BleConnector;
use esp_radio::wifi;
use persistent_storage::kv;
// mod cancel_safe_io;
mod dns_over_tcp;
mod persistent_storage;
mod ws2812_esp_spi_dma;

type Mutex<T> = embassy_sync::mutex::Mutex<CriticalSectionRawMutex, T>;

// When you are okay with using a nightly compiler it's better to use https://docs.rs/static_cell/2/static_cell/macro.make_static.html
macro_rules! mk_static {
    ($t:ty,$val:expr) => {{
        static STATIC_CELL: static_cell::StaticCell<$t> = static_cell::StaticCell::new();
        #[deny(unused_attributes)]
        let x = STATIC_CELL.uninit().write($val);
        x
    }};
}

macro_rules! many_errors {
    (enum $name:ident { $( $variant:ident $( ($ty:ty) )? ),* $(,)? }) => {
        #[derive(defmt::Format)]
        enum $name { $( $variant $( ($ty) )?, )* }
        $( $( impl From<$ty> for $name { #[inline(always)] fn from(v: $ty) -> Self { Self::$variant(v) } } )? )*
    };
}

/// Returns `Some((method, pathname, content_length, body_begin))`, or `None` if header not finished yet. To prevent infinity waiting or oom by hacker's illegal request, outer caller should limit the buf size and set socket timeout. The `method` and `pathname` may illegal too.
fn parse_http_request(buf: &[u8]) -> Option<(&[u8], &[u8], usize, usize)> {
    const MARK: &[u8] = b"\r\n\r\n"; // the header end mark
    let idx = buf
        .array_windows::<{ MARK.len() }>()
        .position(|s| s == MARK)?;
    let body_begin = idx + MARK.len();
    let mut splitted = buf.split(|c| *c == b' ');
    let method = splitted.next()?;
    let pathname = splitted.next()?;
    let mut content_length = 0;
    let header_region = &buf[..body_begin]; // includes the mark, assume every header ended with newline
    const CL_KEY: &[u8] = b"\nContent-Length:";
    if let Some(pos) = header_region
        .array_windows::<{ CL_KEY.len() }>()
        .position(|s| s.eq_ignore_ascii_case(CL_KEY))
    {
        let v_begin = pos + CL_KEY.len();
        if let Some(v_len) = header_region[v_begin..]
            .iter()
            .position(|&c| c == b'\r' || c == b'\n')
            && let Ok(s) = str::from_utf8(&header_region[v_begin..(v_begin + v_len)])
            && let Ok(len) = s.trim().parse()
        {
            content_length = len;
        }
    }
    Some((method, pathname, content_length, body_begin))
}

/// Parse the tricky encoding like `"key1=value1\x1fkey2=the value 2 contains\nnew\nline\x1f"`, order fixed, never escaped, `'\x1f'` is "unit separator" control char.
///
/// # Examples
///
/// ```
/// let req_body = b"key1=value1\x1fkey2=the value 2 contains\nnew\nline\x1f";
/// let mut get_field = parse_tricky_encoding(req_body);
/// let value1 = get_field(b"key1");
/// let value2 = get_field(b"key2");
/// ```
fn parse_tricky_encoding<'a>(data: &'a [u8]) -> impl FnMut(&[u8]) -> &'a [u8] {
    let mut fields = data.split(|b| *b == b'\x1f').filter_map(|pair| {
        let i = pair.iter().position(|b| *b == b'=')?;
        Some((&pair[..i], &pair[i + 1..]))
    });
    move |k| fields.next().filter(|p| p.0 == k).unwrap().1
}

// static DEVICE_ID:

/*
type Cipher = embedded_tls_hardware::esp_hal::HwAes128GcmSha256;
use embedded_tls::pki::CertVerifier;
use embedded_tls::{Certificate, CryptoProvider, CryptoRngCore, TlsClock, TlsVerifier};
use embedded_tls::{CertificateRef, CertificateVerifyRef, TlsCipherSuite};
struct NoClock;
impl TlsClock for NoClock {
    fn now() -> Option<u64> {
        None
    }
}
struct ChainTrimVerifier<C: TlsCipherSuite, const S: usize>(CertVerifier<'static, C, NoClock, S>);
impl<C: TlsCipherSuite, const S: usize> TlsVerifier<C> for ChainTrimVerifier<C, S> {
    fn set_hostname_verification(&mut self, hostname: &str) -> Result<(), TlsError> {
        self.0.set_hostname_verification(hostname)
    }
    fn verify_certificate(
        &mut self,
        transcript: &<C as TlsCipherSuite>::Hash,
        mut cert: CertificateRef<'_>,
    ) -> Result<(), TlsError> {
        // some servers send the root / cross-signed root at the end, embedded-tls pki verifies a linear chain from our trust anchor, so keep the useful chain only
        if cert.entries.len() > 2 {
            // cert.entries.truncate(1);
            cert.entries.truncate(cert.entries.len() - 1);
        }
        self.0.verify_certificate(transcript, cert)
    }
    fn verify_signature(&mut self, verify: CertificateVerifyRef) -> Result<(), TlsError> {
        self.0.verify_signature(verify)
    }
}
struct MyProvider<RNG> {
    rng: RNG,
}
impl<RNG: CryptoRngCore> CryptoProvider for MyProvider<RNG> {
    type CipherSuite = Cipher;
    type Signature = [u8; 0]; // useless, it is about client cert verify
    fn rng(&mut self) -> impl CryptoRngCore {
        &mut self.rng
    }
    fn verifier(&mut self) -> Result<&mut impl TlsVerifier<Self::CipherSuite>, TlsError> {
        Err::<&mut embedded_tls::NoVerify, _>(embedded_tls::TlsError::Unimplemented)
    }
}
*/

many_errors! { enum MqttUpError { Dns, Connect(embassy_net::tcp::ConnectError), Tls, Mqtt } }
async fn mqtt_up(stack: embassy_net::Stack<'_>, only_try_connect: bool) -> Result<(), MqttUpError> {
    // define buffers as static, to avoid take too much function stack space
    static NET_BUFS: Mutex<(
        [u8; 1536], // tcp_rx
        [u8; 1536], // tcp_tx
        [u8; 4096], // tls_rx
        [u8; 2048], // tls_tx
        [u8; 1024], // mqtt_rx
        [u8; 1024], // mqtt_tx
    )> = Mutex::new(([0; _], [0; _], [0; _], [0; _], [0; _], [0; _]));
    let (tcp_rx, tcp_tx, tls_rx, tls_tx, mqtt_rx, mqtt_tx) = &mut *NET_BUFS.try_lock().unwrap();

    let buf_host = &mut [0u8; 64];
    let buf_port = &mut [0u8; 8];
    let host = kv::mqtt_host_get(buf_host).await.unwrap();
    let port = kv::mqtt_port_get(buf_port).await.unwrap();
    let host = str::from_utf8(host).unwrap();
    let port = str::from_utf8(port).unwrap().parse::<u16>().unwrap();
    info!("wanna to query domain: {}", host);
    // socket.connect(IpEndpoint { addr: "118.31.164.111".parse().unwrap(), port }).await.unwrap(); info!("connected with ip without dns query");
    let dns_buf = &mut tls_rx[0..512]; // temporary borrow, thanks to the rust borrow checker
    let addr = dns_over_tcp::query_type_a(stack, tcp_rx, tcp_tx, dns_buf, host).await;
    let addr = embassy_net::IpAddress::Ipv4(addr.or(Err(MqttUpError::Dns))?);
    info!("got addr: {}", addr);
    let mut socket = TcpSocket::new(stack, tcp_rx, tcp_tx);
    socket.connect(IpEndpoint { addr, port }).await?;

    // extract data array from text file: curl -L https://assets.emqx.com/data/emqxsl-ca.crt | grep -v \- | base64 -d | od -An -v -tu1 | sed -E ':a;N;$!ba;s/[[:space:]]+/,/g'
    // in tls, max_fragment_length (rfc 6066) and record_size_limit (rfc 8449) are rarely supported, set tls_rx size to 4096 causes warning, and disconnected when encountering large records, but still safe, see https://github.com/rustls/rustls/issues/585#issuecomment-803130069
    let mut tls = TlsConnection::new(socket, tls_rx, tls_tx);
    let tls_cfg = TlsConfig::new()
        .with_server_name(host)
        .enable_rsa_signatures();
    let trng = Trng::try_new().unwrap(); // 在 RF 子系统（wifi/bt）已经启用之后，硬件 RNG 会混入物理噪声，输出就可视为真随机。此时 Trng::try_new 才不会出 Err
    let crypto_provider = embedded_tls::UnsecureProvider::new::<HwAes128GcmSha256>(trng); // 暂时先用 Unsecure 的糊弄
    info!("tls try open");
    if let Err(e) = tls.open(TlsContext::new(&tls_cfg, crypto_provider)).await {
        warn!("tls open error: {}", e);
        return Err(MqttUpError::Tls);
    }
    info!("tls open ok");

    if only_try_connect {
        tls.close().await.ok();
        return Ok(());
    }

    // no = 694304, core-json = 715872, serde-json-core = 703200, serde-json = bigger
    use serde::{Deserialize, Serialize};
    #[derive(Deserialize, Serialize)]
    struct Data<'a> {
        value: u32,
        message: &'a str,
    }
    let message = b"{\"value\":10,\"message\":\"Hello, World!\"}";
    let (data, _remainder) = serde_json_core::from_slice::<Data<'_>>(message).unwrap();
    assert_eq!(data.value, 10);
    assert_eq!(data.message, "Hello, World!");
    let mut deserialized = [0u8; 256];
    let len = serde_json_core::to_slice(&data, &mut deserialized[..]).unwrap();
    assert_eq!(&deserialized[..len], message);

    use minimq::{Buffers, ConfigBuilder, Publication, QoS, Session};
    use minimq::{SubscriptionOptions, TopicFilter};
    let config = ConfigBuilder::new(Buffers::new(mqtt_rx, mqtt_tx))
        .keepalive_interval(30)
        .session_expiry_interval(3600)
        // .auth(DEVICE_ID, MQTT_PASSWORD)
        // .unwrap()
        // .client_id(DEVICE_ID)
        // .unwrap()
    ;
    let mut session = Session::new(config);
    let topic_command = concat!("device/", "device_id", "/command"); // todo: use the storage device id
    let topic_command = TopicFilter::new(topic_command)
        .options(SubscriptionOptions::default().maximum_qos(QoS::AtLeastOnce)); // disable qos 2
    let topic_event = concat!("device/", "device_id", "/event");
    if let Err(e) = session.connect(tls).await {
        warn!("mqtt session.connect error: {}", alloc::format!("{:?}", e));
        return Err(MqttUpError::Mqtt);
    }
    session
        .subscribe(&[topic_command], &[])
        .await
        .or(Err(MqttUpError::Mqtt))?;
    info!("mqtt subscribed");
    loop {
        match session.poll().await {
            Ok(Some(msg)) => {
                info!(
                    "mqtt received, topic: {}, qos: {}, payload: {}",
                    msg.topic(),
                    msg.qos() as u8,
                    msg.payload(),
                );
                let publication =
                    Publication::new(topic_event, "the-publish-payload").qos(QoS::AtMostOnce); // qos 0
                session
                    .publish(publication)
                    .await
                    .or(Err(MqttUpError::Mqtt))?;
            }
            Ok(None) => {} // do nothing
            Err(e) => {
                warn!("mqtt session.poll error: {}", alloc::format!("{:?}", e));
                return Err(MqttUpError::Mqtt); // ask caller to handle reconnect
            }
        }
    }

    // 暂时先不管 cancel safe 的事情，说不定直接 drop 掉没这个问题呢？
}

// TODO: 以后可以手填自定义 broker
/// Contains "normal procedure" and "wifi provisioning procedure":
/// - 隐含约定：
///   - 若 ssid 存在且不为空，才表示“之前成功连接过”。password 可以为空（公共接入点）。
/// 1. 初始化 wifi 栈。
/// 2. 从 flash 读 ssid 和 password，尝试连接。若不存在，或者连接失败，就打开 ap，让用户连 ap 配网。
/// 3. 配网完成并且测试了网络正常后，写 ssid 和 password 到 flash，关闭 ap，回到前一步。
/// - todo: 使用 "Easy Connect"，似乎可以打印一张二维码贴上去 https://docs.espressif.com/projects/esp-idf/zh_CN/stable/esp32c3/api-reference/network/esp_dpp.html
#[embassy_executor::task]
async fn radio_wifi_task(peripheral_wifi: esp_hal::peripherals::WIFI<'static>) {
    let rng = Rng::new();
    let seed = (rng.random() as u64) << 32 | rng.random() as u64;
    let (mut wifi_controller, wifi_interfaces) =
        wifi::new(peripheral_wifi, Default::default()).unwrap();
    // wifi_controller.set_power_saving(wifi::PowerSaveMode::None).unwrap(); // not useful at all
    let ap_gateway_ip = Ipv4Addr::new(192, 168, 2, 1);
    let ap_net_cfg = embassy_net::Config::ipv4_static(embassy_net::StaticConfigV4 {
        address: Ipv4Cidr::new(ap_gateway_ip, 24),
        gateway: Some(ap_gateway_ip),
        dns_servers: Default::default(),
    });
    let sta_net_cfg = embassy_net::Config::dhcpv4({
        let mut cfg = embassy_net::DhcpConfig::default();
        cfg.hostname = Some("kmbed3".try_into().unwrap()); // feature dhcpv4-hostname
        cfg
    });
    use embassy_net::StackResources as NetStackRes;
    let ap_res = mk_static!(NetStackRes::<3>, NetStackRes::<_>::new());
    let sta_res = mk_static!(NetStackRes::<3>, NetStackRes::<_>::new()); // too less will cause panic
    let (ap_stack, mut ap_runner) =
        embassy_net::new(wifi_interfaces.access_point, ap_net_cfg, ap_res, seed);
    let (sta_stack, mut sta_runner) =
        embassy_net::new(wifi_interfaces.station, sta_net_cfg, sta_res, seed);
    /// Wait with timeout = 14 * 500ms = 7s
    async fn wait_for_dhcp(stack: &embassy_net::Stack<'_>) -> Result<(), ()> {
        for _ in 0..14 {
            Timer::after_millis(500).await;
            // stack.wait_config_up().await;
            if let Some(config) = stack.config_v4() {
                let ip = config.address.address();
                let mac = stack.hardware_address();
                info!("wifi connected with dhcp, ip: {}, mac: {}", ip, mac);
                return Ok(());
            }
        }
        info!("wifi wait_for_dhcp timeout");
        Err(())
    }
    loop {
        let buf_ssid = &mut [0u8; 34]; // the standard, ieee 802.11, says ssid len <= 32 and password len <= 64
        let buf_password = &mut [0u8; 66];

        if let (Some(ssid), Some(password)) = {
            let ssid = kv::wifi_ssid_get(buf_ssid).await;
            let password = kv::wifi_password_get(buf_password).await;
            (ssid.filter(|v| !v.is_empty()), password) // empty ssid == not set
        } {
            let wifi_config = wifi::Config::Station(
                wifi::sta::StationConfig::default()
                    .with_scan_method(wifi::sta::ScanMethod::AllChannels) // connect to the best one
                    .with_ssid(ssid)
                    .with_password(str::from_utf8(password).unwrap().into()),
            );
            wifi_controller.set_config(&wifi_config).unwrap(); // 在 set_config 内部的 mode 如果没有变化，例如只是修改了 ssid，是不会断开的；如果 mode 变化就会断开，例如从 ap+sta 到 sta
            let future1 = async {
                match wifi_controller.connect_async().await {
                    Ok(v) => info!("wifi connected, bssid: {}", v.bssid),
                    Err(e) => {
                        info!("wifi failed to connect, {:?}", e);
                        return; // exit async block
                    }
                };
                if wait_for_dhcp(&sta_stack).await.is_err() {
                    return;
                };
                let start_time = Instant::now();
                let mut delay_ms = 1000;
                // while wifi_controller.is_connected() {
                loop {
                    mqtt_up(sta_stack, false).await.ok(); // 只有炸了才返回，如果返回就进入下边的状态。或者，需要改进？万一只是偶尔断网呢？是不是要等用户按按钮确认忘记旧网络？
                    delay_ms = (delay_ms * 2).min(9000); // exponential backoff
                    Timer::after_millis(delay_ms + (seed % 1000)).await; // add extra random to avoid crowds
                    if start_time.elapsed().as_secs() > 50 {
                        delay_ms = 1000;
                    }
                }
                // todo: 可能需要尝试重连 wifi，直到用户按下按键忘记 wifi
            };
            embassy_futures::select::select(future1, sta_runner.run()).await; // use select() to exit here
        }

        assert!(!wifi_controller.is_connected());
        // set ssid to empty
        kv::wifi_ssid_set(b"").await;
        // create ap + sta, todo: captive portal
        let mut wifi_config = wifi::Config::AccessPointStation(
            wifi::sta::StationConfig::default()
                .with_scan_method(wifi::sta::ScanMethod::AllChannels),
            wifi::ap::AccessPointConfig::default()
                .with_max_connections(4)
                .with_ssid("kmbed3"), // with_password is not supported, see https://github.com/esp-rs/esp-hal/issues/1610
        );
        wifi_controller.set_config(&wifi_config).unwrap();
        let future1 = async {
            ap_stack.wait_config_up().await;
            info!("wifi ap ssid: kmbed3, entry: http://192.168.2.1");
            let (tcp_rx, tcp_tx) = (&mut [0; 1536], &mut [0; 1536]);
            let mut socket = TcpSocket::new(ap_stack, tcp_rx, tcp_tx);
            socket.set_timeout(Some(Duration::from_secs(5)));
            use embedded_io_async::Write;
            async fn close_socket(socket: &mut TcpSocket<'_>, caused_by_error: bool) {
                if caused_by_error {
                    let v = b"HTTP/1.1 500 Internal Server Error\r\nConnection: close\r\n\r\n";
                    socket.write_all(v).await.ok();
                }
                socket.flush().await.ok();
                Timer::after_millis(5).await;
                socket.close();
                Timer::after_millis(5).await;
                socket.abort();
                Timer::after_millis(5).await;
            }
            loop {
                // only attempt to serve one connection at a time, avoid oom
                if let Err(e) = socket.accept(80).await {
                    info!("wifi ap socket accept error: {:?}", e);
                    Timer::after_millis(200).await;
                    continue;
                }
                info!("wifi ap socket accepted");
                let mut req_method: &mut [u8] = &mut [0u8; 8];
                let mut req_pathname: &mut [u8] = &mut [0u8; 64];
                let mut req_content_length = 0;
                let mut req_body_begin = 0; // if not zero, headers already parsed
                let mut buf = [0u8; 768];
                let mut len = 0;
                let reading_result = loop {
                    if req_body_begin != 0 && len - req_body_begin >= req_content_length {
                        break Ok(());
                    }
                    match socket.read(&mut buf[len..]).await {
                        Err(_) => break Err(()),
                        Ok(0) => break Ok(()), // got the eof
                        Ok(n) => len += n,
                    };
                    if req_body_begin != 0 {
                        continue;
                    }
                    let Some((method, pathname, content_length, body_begin)) =
                        parse_http_request(&buf[..len])
                    else {
                        continue;
                    };
                    if method.len() > req_method.len() || pathname.len() > req_pathname.len() {
                        break Err(());
                    }
                    req_method = &mut req_method[..method.len()];
                    req_pathname = &mut req_pathname[..pathname.len()];
                    req_method.copy_from_slice(method);
                    req_pathname.copy_from_slice(pathname);
                    req_content_length = content_length;
                    req_body_begin = body_begin;
                };
                if reading_result.is_err() {
                    close_socket(&mut socket, true).await; // please NEVER forget `close_socket` before any `continue`, otherwise, accept error: InvalidState
                    continue;
                }
                let req_body = &buf[req_body_begin..len];
                info!(
                    "wifi ap http req method: {}, pathname: {}, content_length: {}, body: {}",
                    str::from_utf8(req_method).unwrap(),
                    str::from_utf8(req_pathname).unwrap(),
                    req_content_length,
                    str::from_utf8(req_body).unwrap(),
                );
                // https://stackoverflow.com/q/13821263 // https://github.com/MetaCubeX/mihomo/issues/2682 // no_proxy='192.168.0.0/24'
                const RESPONSE_200_OK: &[u8] = b"\
                HTTP/1.1 200 OK\r\n\
                Connection: close\r\n\
                Cache-Control: no-store\r\n\
                Content-Type: text/html; charset=utf-8\r\n\
                \r\n";
                if req_method == b"GET" && req_pathname == b"/" {
                    const BODY: &[u8] = include_bytes!("ap.html");
                    socket.write_all(RESPONSE_200_OK).await.ok();
                    socket.write_all(BODY).await.ok();
                    close_socket(&mut socket, false).await;
                    continue;
                }
                if req_method == b"GET" && req_pathname == b"/api/get-config" {
                    let buf_device_id = &mut [0u8; 16]; // cautions about these length limit
                    let buf_mqtt_host = &mut [0u8; 64];
                    let buf_mqtt_port = &mut [0u8; 8];
                    let buf_mqtt_password = &mut [0u8; 16];
                    let buf_wifi_ssid = &mut *buf_ssid; // borrow existed buffer
                    let buf_wifi_password = &mut *buf_password;
                    let device_id = kv::device_id_get(buf_device_id).await;
                    let mqtt_host = kv::mqtt_host_get(buf_mqtt_host).await;
                    let mqtt_port = kv::mqtt_port_get(buf_mqtt_port).await;
                    let mqtt_password = kv::mqtt_password_get(buf_mqtt_password).await;
                    let wifi_ssid = kv::wifi_ssid_get(buf_wifi_ssid).await;
                    let wifi_password = kv::wifi_password_get(buf_wifi_password).await;
                    socket.write_all(RESPONSE_200_OK).await.ok();
                    socket.write_all(b"device_id=").await.ok();
                    socket.write_all(device_id.unwrap_or(b"")).await.ok();
                    socket.write_all(b"\x1fmqtt_host=").await.ok();
                    socket.write_all(mqtt_host.unwrap_or(b"")).await.ok();
                    socket.write_all(b"\x1fmqtt_port=").await.ok();
                    socket.write_all(mqtt_port.unwrap_or(b"")).await.ok();
                    socket.write_all(b"\x1fmqtt_password=").await.ok();
                    socket.write_all(mqtt_password.unwrap_or(b"")).await.ok();
                    socket.write_all(b"\x1fwifi_ssid=").await.ok();
                    socket.write_all(wifi_ssid.unwrap_or(b"")).await.ok();
                    socket.write_all(b"\x1fwifi_password=").await.ok();
                    socket.write_all(wifi_password.unwrap_or(b"")).await.ok();
                    socket.write_all(b"\x1f").await.ok();
                    close_socket(&mut socket, false).await;
                    continue;
                }
                if req_method == b"POST" && req_pathname == b"/api/wifi-try-connect" {
                    let mut get_field = parse_tricky_encoding(req_body);
                    let device_id = get_field(b"device_id");
                    let mqtt_host = get_field(b"mqtt_host");
                    let mqtt_port = get_field(b"mqtt_port");
                    let mqtt_password = get_field(b"mqtt_password");
                    let wifi_ssid = get_field(b"wifi_ssid");
                    let wifi_password = get_field(b"wifi_password");
                    socket.write_all(RESPONSE_200_OK).await.ok();
                    kv::device_id_set(device_id).await;
                    kv::mqtt_host_set(mqtt_host).await;
                    kv::mqtt_port_set(mqtt_port).await;
                    kv::mqtt_password_set(mqtt_password).await;
                    kv::wifi_ssid_set(wifi_ssid).await;
                    kv::wifi_password_set(wifi_password).await;
                    // do not close socket, let's return status step by step, now try to connect wifi and server on internet
                    socket.write_all(b"[connecting_wifi]").await.ok(); // <- report status
                    // 我们前面提到过，这样设置 wifi_config 不会导致 ap 断开。但是，发送消息时，偶尔会有警告 "[WARN ] esp_wifi_internal_tx returned error: 12309", may be normal? https://docs.espressif.com/projects/esp-idf/en/latest/esp32c3/api-reference/error-codes.html#:~:text=ESP_ERR_WIFI_NOT_ASSOC
                    if let wifi::Config::AccessPointStation(sta, ap) = wifi_config {
                        let password = str::from_utf8(wifi_password).unwrap().into();
                        let sta = sta.with_ssid(wifi_ssid).with_password(password);
                        wifi_config = wifi::Config::AccessPointStation(sta, ap)
                    } else {
                        unreachable!();
                    };
                    wifi_controller.set_config(&wifi_config).unwrap();
                    match wifi_controller.connect_async().await {
                        Ok(v) => info!("wifi connected, bssid: {}", v.bssid),
                        Err(e) => {
                            info!("wifi failed to connect, {:?}", e);
                            close_socket(&mut socket, true).await;
                            continue;
                        }
                    };
                    if wait_for_dhcp(&sta_stack).await.is_err() {
                        close_socket(&mut socket, true).await;
                        continue;
                    };
                    socket.write_all(b"[connecting_server]").await.ok(); // <- report status
                    // try connect to mqtt server, it returns after tls ok
                    let timeout = Duration::from_secs(9);
                    match mqtt_up(sta_stack, true).with_timeout(timeout).await {
                        Ok(Ok(())) => info!("wifi check internet server ok"),
                        e => {
                            info!("wifi check internet server failed, {:?}", e);
                            close_socket(&mut socket, true).await;
                            continue;
                        }
                    }
                    // all fine, write into storage, then break out this wifi init procedure, go to normal procedure, the ap will be closed soon
                    kv::wifi_ssid_set(wifi_ssid).await;
                    kv::wifi_password_set(wifi_password).await;
                    socket.write_all(b"[connected]").await.ok(); // <- report status
                    close_socket(&mut socket, false).await;
                    break; // break out here, will switch to the non-ap wifi_config
                }
                // if req_method == b"POST" && req_pathname == b"/api/info" {}
                // all case missed
                close_socket(&mut socket, true).await;
            }
        };
        // increase dhcp max clients to 4 because some devices may auto connect to this public ap
        let mut dhcp_server = leasehund::DhcpServer::<4, 1>::new(
            ap_gateway_ip,                   // server ip
            Ipv4Addr::new(255, 255, 255, 0), // subnet mask
            ap_gateway_ip,                   // router / gateway
            ap_gateway_ip,                   // dns server
            Ipv4Addr::new(192, 168, 2, 11),  // ip pool start
            Ipv4Addr::new(192, 168, 2, 19),  // ip pool end
        );
        embassy_futures::select::select4(
            future1,
            dhcp_server.run(ap_stack),
            ap_runner.run(),
            sta_runner.run(),
        )
        .await;
    }
}

#[embassy_executor::task]
async fn radio_bt_task(peripheral_bt: esp_hal::peripherals::BT<'static>) {
    let _ble_connector = BleConnector::new(peripheral_bt, Default::default()).unwrap();
    // let _ble_controller = trouble_host::prelude::ExternalController::<_, 1>::new(ble_connector);
    // todo: 干点好玩的
}

static LED_D4: OnceLock<Mutex<Output>> = OnceLock::new(); // never use `assign_resources` // 对于仅输出，或者很少输入的外设，用这个 OnceLock<Mutex<T>> 比较合适
static LED_D5: OnceLock<Mutex<Output>> = OnceLock::new();

esp_bootloader_esp_idf::esp_app_desc!(); // creates a default app-descriptor required by the esp-idf bootloader
#[allow(clippy::large_stack_frames)] // it's not unusual to allocate larger buffers etc. in main
#[esp_rtos::main]
async fn main(spawner: Spawner) {
    let config = esp_hal::Config::default(); // .with_cpu_clock(esp_hal::clock::CpuClock::max())
    let peripherals = esp_hal::init(config);

    // the coex needs more ram, so add some more
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 64 * 1024);
    esp_alloc::heap_allocator!(size: 64 * 1024);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let sw_interrupt = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    esp_rtos::start(timg0.timer0, sw_interrupt.software_interrupt0);

    use esp_hal::aes::{AesBackend, AesWorkQueueDriver};
    use esp_hal::sha::{ShaBackend, ShaWorkQueueDriver};
    let aes_backend = mk_static!(AesBackend, AesBackend::new(peripherals.AES));
    mk_static!(AesWorkQueueDriver, aes_backend.start()); // static, never drop
    let sha_backend = mk_static!(ShaBackend, ShaBackend::new(peripherals.SHA));
    mk_static!(ShaWorkQueueDriver, sha_backend.start()); // static, never drop

    kv::init(peripherals.FLASH);
    // for testing, delete ssid, force re-init wifi
    // kv::wifi_ssid_set(b"").await;
    spawner.spawn(radio_wifi_task(peripherals.WIFI).unwrap());
    // spawner.spawn(radio_bt_task(peripherals.BT).unwrap());

    // 在 esp-hal 中有很多函数类似 button.wait_for_falling_edge，与 embedded-hal 的 trait 函数同名，导致调用时未使用 embedded-hal 公共抽象接口。略有不同（不返回 Result），这里忍了
    // use embedded_hal::digital::StatefulOutputPin;
    // use embedded_hal_async::digital::Wait;
    // async fn run_buttons(mut button: impl Wait, mut led: impl StatefulOutputPin) {
    //     loop {
    //         button.wait_for_falling_edge().await.unwrap();
    //         led.toggle().unwrap();
    //         Timer::after_millis(20).await; // throttle
    //         button.wait_for_rising_edge().await.unwrap();
    //     }
    // }

    let led_d4 = Output::new(peripherals.GPIO12, Level::Low, Default::default());
    let led_d5 = Output::new(peripherals.GPIO13, Level::Low, Default::default());
    LED_D4.init(Mutex::new(led_d4)).unwrap();
    LED_D5.init(Mutex::new(led_d5)).unwrap();
    // LED.try_lock().unwrap().replace(led);

    let future1 = async {
        let mut mos_2 = Output::new(peripherals.GPIO2, Level::Low, Default::default());
        mos_2.set_high(); // on
        let mut button = Input::new(peripherals.GPIO9, Default::default());
        loop {
            button.wait_for_falling_edge().await;
            // todo: use channel for communication
            // 如果另一边忽然有任务需要请求 button，怎么插入到这里？
            let mut led_d4 = LED_D4.try_get().unwrap().lock().await;
            led_d4.toggle();
            let mut led_d5 = LED_D5.try_get().unwrap().lock().await;
            led_d5.toggle();
            Timer::after_millis(20).await; // throttle
            button.wait_for_rising_edge().await;
            mos_2.toggle(); // on
        }
    };

    let future2 = async {
        if true {
            return;
        }
        let temperature_sensor =
            TemperatureSensor::new(peripherals.TSENS, Default::default()).unwrap();
        let i2c = I2c::new(peripherals.I2C0, Default::default())
            .unwrap()
            .with_sda(peripherals.GPIO4) // green
            .with_scl(peripherals.GPIO5) // yellow
            .into_async();
        let mut _aht30 = aht30::Aht20Async::new(aht30::AHT20_DEFAULT_ADDR, i2c, Delay);
        // aht30.calibrate().await.unwrap();

        let mut delay_secs = 5;
        info!("hello world");
        loop {
            let esp32_temperature = temperature_sensor.get_temperature().to_celsius();
            info!("esp32: temperature = {} celsius", esp32_temperature);
            // let (humidity, temperature) = aht30.read(true).await.unwrap().decode();
            // info!(
            //     "aht30: humidity = {} percent, temperature = {} celsius",
            //     humidity, temperature
            // );
            Timer::after_secs(delay_secs).await;
            if delay_secs < 60 {
                delay_secs += 2;
            }
        }
    };

    let future3 = async {
        if true {
            return;
        }
        // always use spi instead of rmt, because spi is widely supported in many mcus, and esp32c3 rmt jitter (especially while wifi on) is irretrievable, see https://docs.espressif.com/projects/esp-faq/en/latest/software-framework/peripherals/rmt.html
        // the 12cm pc fan (12025) has 12 leds, with pins define: "[GND] [ ] [DATA] [5V]" , and the size: https://pica.zhimg.com/v2-1fa4511b9d03bc7ed97ceb5e356cf382_1440w.jpg
        // todo: use the "and gate" or gpio matrix, allow use with other spi devices
        use esp_hal::dma::{DmaRxBuf, DmaTxBuf};
        use smart_leds::{RGB8, SmartLedsWriteAsync};
        const NUM_LEDS: usize = 12;
        let (rx_buf, rx_desc, tx_buf, tx_desc) = esp_hal::dma_buffers!(NUM_LEDS * 12); // NUM_LEDS * 12
        let _dma_rx_buf = DmaRxBuf::new(rx_desc, rx_buf).unwrap();
        let dma_tx_buf = DmaTxBuf::new(tx_desc, tx_buf).unwrap();
        let spi_config = esp_hal::spi::master::Config::default()
            .with_frequency(Rate::from_mhz(3))
            .with_mode(esp_hal::spi::Mode::_0);
        let spi = esp_hal::spi::master::Spi::new(peripherals.SPI2, spi_config)
            .unwrap()
            // .with_sck(peripherals.GPIO2)
            .with_mosi(peripherals.GPIO8)
            .with_dma(peripherals.DMA_CH0)
            .into_async();
        let mut leds = ws2812_esp_spi_dma::Ws2812EspSpiDma {
            spi: Some(spi),
            dma_buf: Some(dma_tx_buf),
        };
        const BRIGHTNESS: u16 = 4; // range: [0, 8]
        fn calc_color(i: u8) -> u8 {
            let v = match i {
                0..85 => 0,
                85..170 => (i - 85) * 3,
                _ => 255 - (i - 170) * 3,
            };
            (v as u16 * BRIGHTNESS / 8) as u8
        }
        let mut data = [RGB8::default(); NUM_LEDS];
        let mut hue_base: u8 = 0;
        let mut ticker = Ticker::every(Duration::from_millis(40)); // 40ms = 1000ms / 25fps
        loop {
            let mut hue = hue_base;
            for d in &mut data {
                hue = hue.wrapping_add(const { 256 / NUM_LEDS } as u8);
                d.r = calc_color(hue);
                d.g = calc_color(hue.wrapping_add(85));
                d.b = calc_color(hue.wrapping_add(170));
            }
            // let now = Instant::now();
            leds.write(data).await.unwrap();
            // info!("neopixel: max time in recent 5 write = {} us", now.elapsed().as_micros());
            hue_base = hue_base.wrapping_add(5);
            ticker.next().await;
        }
    };

    embassy_futures::join::join3(future1, future2, future3).await;
}
