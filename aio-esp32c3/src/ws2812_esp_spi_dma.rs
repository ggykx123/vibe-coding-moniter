// rewrite from https://github.com/tdfischer/figments/raw/0dc5f206d6e556f4eb84109cf82488c89448fb87/figments-esp32-ws2812-dma/src/lib.rs
// the ws2812-spi crate did not use dma, so we use this instead
use esp_hal::Async;
use esp_hal::dma::DmaTxBuf;
use esp_hal::spi::master::SpiDma;
use smart_leds::{RGB8, SmartLedsWriteAsync};

pub struct Ws2812EspSpiDma<'a> {
    pub spi: Option<SpiDma<'a, Async>>,
    pub dma_buf: Option<DmaTxBuf>,
}

impl<'a> SmartLedsWriteAsync for Ws2812EspSpiDma<'a> {
    type Error = esp_hal::spi::Error;
    type Color = RGB8;
    async fn write<T, I>(&mut self, iterator: T) -> Result<(), Self::Error>
    where
        T: IntoIterator<Item = I>,
        I: Into<Self::Color>,
    {
        let mut spi_buf = self.dma_buf.take().unwrap();
        let spi_buf_slice = spi_buf.as_mut_slice();
        let mut spi_buf_idx = 0;
        for pix in iterator {
            let pix: RGB8 = pix.into();
            for mut data in [pix.g, pix.r, pix.b] {
                let patterns = [0b1000_1000, 0b1000_1110, 0b11101000, 0b11101110];
                if spi_buf_idx > spi_buf_slice.len() - 4 {
                    unreachable!();
                }
                for _ in 0..4 {
                    let bits = (data & 0b1100_0000) >> 6;
                    spi_buf_slice[spi_buf_idx] = patterns[bits as usize];
                    spi_buf_idx += 1;
                    data <<= 2;
                }
            }
        }
        spi_buf.set_length(spi_buf_idx);
        // defmt::info!("spi_buf_idx={}", spi_buf_idx); // NUM_LEDS * 12
        let spi = self.spi.take().unwrap();
        let write_result = spi.write(spi_buf_idx, spi_buf);
        match write_result {
            Ok(mut result) => {
                result.wait_for_done().await; // question: where should this be called, may be before spi.write?
                let (spi, buf) = result.wait();
                self.spi = Some(spi);
                self.dma_buf = Some(buf);
                Ok(())
            }
            Err((err, spi, buf)) => {
                self.spi = Some(spi);
                self.dma_buf = Some(buf);
                Err(err)
            }
        }
    }
}
