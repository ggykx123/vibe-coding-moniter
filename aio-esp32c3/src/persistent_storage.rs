/// Persistent storage. example: https://raw.githubusercontent.com/tweedegolf/sequential-storage/refs/heads/master/example/src/main.rs
use crate::Mutex;
use defmt::info;
use embassy_embedded_hal::adapter::BlockingAsync;
use embassy_time::Instant;
use esp_storage::FlashStorage;
use sequential_storage::cache::NoCache;
use sequential_storage::map::{MapConfig, MapStorage};

pub mod kv {
    use super::*;
    type KeyValue = MapStorage<u16, BlockingAsync<FlashStorage<'static>>, NoCache>; // use u16 as key
    static M: Mutex<Option<(KeyValue, [u8; 512])>> = Mutex::new(None); // buffer size must hold any serialized key + value seen while scanning the map
    async fn store_u8s(k: u16, v: &[u8]) {
        let mut m = M.lock().await;
        let (kv, tmp_buf) = m.as_mut().unwrap(); // use `Option` is more lightweight than `OnceLock`
        kv.store_item(tmp_buf, &k, &v).await.unwrap();
    }
    async fn fetch_u8s(k: u16, out_v: &mut [u8]) -> Option<&[u8]> {
        let mut m = M.lock().await;
        let (kv, tmp_buf) = m.as_mut().unwrap();
        let v: &[u8] = kv.fetch_item(tmp_buf, &k).await.unwrap()?;
        let ret = &mut out_v[..v.len()];
        ret.copy_from_slice(v);
        Some(ret)
    }
    async fn store_u32(k: u16, v: u32) {
        let mut m = M.lock().await;
        let (kv, tmp_buf) = m.as_mut().unwrap();
        kv.store_item(tmp_buf, &k, &v).await.unwrap();
    }
    async fn fetch_u32(k: u16) -> Option<u32> {
        let mut m = M.lock().await;
        let (kv, tmp_buf) = m.as_mut().unwrap();
        kv.fetch_item(tmp_buf, &k).await.unwrap()
    }
    macro_rules! kv_define {
        ($($key:ident = $id:literal : $ty:ident : $get:ident : $set:ident;)*) => {
            $(kv_define!(@one $key = $id : $ty : $get : $set);)*
        };
        (@one $key:ident = $id:literal : u8s : $get:ident : $set:ident) => {
            const $key: u16 = $id;
            pub async fn $get(out_v: &mut [u8]) -> Option<&[u8]> { fetch_u8s($key, out_v).await }
            pub async fn $set(v: &[u8]) { store_u8s($key, v).await }
        };
        (@one $key:ident = $id:literal : u32 : $get:ident : $set:ident) => {
            const $key: u16 = $id;
            pub async fn $get() -> Option<u32> { fetch_u32($key).await }
            pub async fn $set(v: u32) { store_u32($key, v).await }
        };
    }
    kv_define! {
        K_DEVICE_ID = 1 : u8s : device_id_get : device_id_set;
        K_MQTT_HOST = 2 : u8s : mqtt_host_get : mqtt_host_set;
        K_MQTT_PORT = 3 : u8s : mqtt_port_get : mqtt_port_set;
        K_MQTT_PASSWORD = 4 : u8s : mqtt_password_get : mqtt_password_set;
        K_WIFI_SSID = 5 : u8s : wifi_ssid_get : wifi_ssid_set;
        K_WIFI_PASSWORD = 6 : u8s : wifi_password_get : wifi_password_set;
        K_POWER_CYCLE = 7 : u32 : power_cycle_get : power_cycle_set;
        // next: 8
    }
    pub fn init(peripherals_flash: esp_hal::peripherals::FLASH<'static>) {
        use esp_bootloader_esp_idf::partitions;
        let mut flash = FlashStorage::new(peripherals_flash);
        let mut pt_mem = [0u8; partitions::PARTITION_TABLE_MAX_LEN];
        let pt = partitions::read_partition_table(&mut flash, &mut pt_mem).unwrap();
        // docs recommended to use separate partition instead of default nvs partition // https://docs.espressif.com/projects/esp-idf/en/latest/esp32c3/api-guides/file-system-considerations.html
        let p_type = partitions::PartitionType::Data(partitions::DataPartitionSubType::Undefined);
        let p = pt.find_partition(p_type).unwrap().unwrap();
        assert!(p.label().starts_with(b"storage\0")); // see file partitions.csv
        let kv_cfg = MapConfig::new(p.offset()..(p.offset() + p.len())); // now we use whole partition, we needs multi range in single partition later
        let kv = MapStorage::<u16, _, _>::new(BlockingAsync::new(flash), kv_cfg, NoCache);
        *M.try_lock().unwrap() = Some((kv, [0; _]));
    }
    async fn _kv_test_example() {
        let now = Instant::now();
        device_id_set(b"the-id").await;
        let mut v = [0u8; 64];
        let v: Option<&[u8]> = device_id_get(&mut v).await;
        let got = str::from_utf8(v.unwrap()).unwrap();
        info!("got = {}, duration = {}", got, now.elapsed());
        // less in 2ms in most time
    }
}
