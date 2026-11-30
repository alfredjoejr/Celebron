#![no_std]

#[cfg(test)]
extern crate std;

pub const BLOCK_SIZE: usize = 4096;
pub const SUPERBLOCK_COPIES: u64 = 2;
pub const FIRST_DATA_BLOCK: u64 = SUPERBLOCK_COPIES;
pub const NO_ROOT_BLOCK: u64 = u64::MAX;

const MAGIC: [u8; 8] = *b"CELEFS01";
const FORMAT_VERSION: u16 = 1;
const CHECKSUM_OFFSET: usize = BLOCK_SIZE - core::mem::size_of::<u32>();

pub trait BlockDevice {
    fn block_count(&self) -> u64;
    fn read_block(&mut self, block: u64, buffer: &mut [u8; BLOCK_SIZE]) -> Result<(), DeviceError>;
    fn write_block(&mut self, block: u64, buffer: &[u8; BLOCK_SIZE]) -> Result<(), DeviceError>;
    fn flush(&mut self) -> Result<(), DeviceError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceError {
    Io,
    OutOfRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsError {
    Device(DeviceError),
    DeviceTooSmall,
    InvalidSuperblock,
    VolumeLargerThanDevice,
    GenerationExhausted,
}

impl From<DeviceError> for FsError {
    fn from(error: DeviceError) -> Self {
        Self::Device(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Superblock {
    pub generation: u64,
    pub total_blocks: u64,
    pub root_block: u64,
    pub volume_id: [u8; 16],
}

impl Superblock {
    pub fn encode(&self) -> [u8; BLOCK_SIZE] {
        let mut block = [0; BLOCK_SIZE];
        block[0..8].copy_from_slice(&MAGIC);
        block[8..10].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
        block[10..12].copy_from_slice(&(56u16).to_le_bytes());
        block[12..16].copy_from_slice(&(BLOCK_SIZE as u32).to_le_bytes());
        block[16..24].copy_from_slice(&self.generation.to_le_bytes());
        block[24..32].copy_from_slice(&self.total_blocks.to_le_bytes());
        block[32..40].copy_from_slice(&self.root_block.to_le_bytes());
        block[40..56].copy_from_slice(&self.volume_id);

        let checksum = crc32(&block[..CHECKSUM_OFFSET]);
        block[CHECKSUM_OFFSET..].copy_from_slice(&checksum.to_le_bytes());
        block
    }

    pub fn decode(block: &[u8; BLOCK_SIZE]) -> Result<Self, FsError> {
        let expected_checksum = u32::from_le_bytes(
            block[CHECKSUM_OFFSET..]
                .try_into()
                .map_err(|_| FsError::InvalidSuperblock)?,
        );
        if crc32(&block[..CHECKSUM_OFFSET]) != expected_checksum
            || block[0..8] != MAGIC
            || u16::from_le_bytes([block[8], block[9]]) != FORMAT_VERSION
            || u16::from_le_bytes([block[10], block[11]]) != 56
            || u32::from_le_bytes(block[12..16].try_into().unwrap()) != BLOCK_SIZE as u32
        {
            return Err(FsError::InvalidSuperblock);
        }

        let generation = u64::from_le_bytes(block[16..24].try_into().unwrap());
        let total_blocks = u64::from_le_bytes(block[24..32].try_into().unwrap());
        let root_block = u64::from_le_bytes(block[32..40].try_into().unwrap());
        if generation == 0
            || total_blocks <= FIRST_DATA_BLOCK
            || (root_block != NO_ROOT_BLOCK
                && (root_block < FIRST_DATA_BLOCK || root_block >= total_blocks))
        {
            return Err(FsError::InvalidSuperblock);
        }

        let mut volume_id = [0; 16];
        volume_id.copy_from_slice(&block[40..56]);
        Ok(Self {
            generation,
            total_blocks,
            root_block,
            volume_id,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MountedVolume {
    pub superblock: Superblock,
    pub active_superblock_block: u64,
}

pub fn format<D: BlockDevice>(
    device: &mut D,
    volume_id: [u8; 16],
) -> Result<MountedVolume, FsError> {
    let total_blocks = device.block_count();
    if total_blocks <= FIRST_DATA_BLOCK {
        return Err(FsError::DeviceTooSmall);
    }

    let superblock = Superblock {
        generation: 1,
        total_blocks,
        root_block: NO_ROOT_BLOCK,
        volume_id,
    };
    let encoded = superblock.encode();
    device.write_block(0, &encoded)?;
    device.write_block(1, &encoded)?;
    device.flush()?;

    Ok(MountedVolume {
        superblock,
        active_superblock_block: 0,
    })
}

pub fn mount<D: BlockDevice>(device: &mut D) -> Result<MountedVolume, FsError> {
    if device.block_count() <= FIRST_DATA_BLOCK {
        return Err(FsError::DeviceTooSmall);
    }

    let mut copies = [[0; BLOCK_SIZE]; SUPERBLOCK_COPIES as usize];
    let mut read_errors = [None; SUPERBLOCK_COPIES as usize];
    for (index, buffer) in copies.iter_mut().enumerate() {
        if let Err(error) = device.read_block(index as u64, buffer) {
            read_errors[index] = Some(error);
        }
    }

    let decoded = [
        if read_errors[0].is_none() {
            Superblock::decode(&copies[0]).ok()
        } else {
            None
        },
        if read_errors[1].is_none() {
            Superblock::decode(&copies[1]).ok()
        } else {
            None
        },
    ];

    let selected = match (decoded[0], decoded[1]) {
        (Some(first), Some(second)) if second.generation > first.generation => (second, 1),
        (Some(first), _) => (first, 0),
        (None, Some(second)) => (second, 1),
        (None, None) => {
            if let Some(error) = read_errors.into_iter().flatten().next() {
                return Err(FsError::Device(error));
            }
            return Err(FsError::InvalidSuperblock);
        }
    };

    if selected.0.total_blocks > device.block_count() {
        return Err(FsError::VolumeLargerThanDevice);
    }

    Ok(MountedVolume {
        superblock: selected.0,
        active_superblock_block: selected.1,
    })
}

pub fn commit_root<D: BlockDevice>(
    device: &mut D,
    mounted: &mut MountedVolume,
    new_root_block: u64,
) -> Result<(), FsError> {
    if mounted.active_superblock_block >= SUPERBLOCK_COPIES
        || new_root_block < FIRST_DATA_BLOCK
        || new_root_block >= mounted.superblock.total_blocks
    {
        return Err(FsError::InvalidSuperblock);
    }

    let mut next_superblock = mounted.superblock;
    next_superblock.generation = next_superblock
        .generation
        .checked_add(1)
        .ok_or(FsError::GenerationExhausted)?;
    next_superblock.root_block = new_root_block;
    let next_slot = 1 - mounted.active_superblock_block;

    device.flush()?;
    device.write_block(next_slot, &next_superblock.encode())?;
    device.flush()?;

    mounted.superblock = next_superblock;
    mounted.active_superblock_block = next_slot;
    Ok(())
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;
    use std::vec::Vec;

    struct MemoryDevice {
        blocks: Vec<[u8; BLOCK_SIZE]>,
        fail_reads: [bool; 2],
    }

    impl MemoryDevice {
        fn new(block_count: usize) -> Self {
            Self {
                blocks: vec![[0; BLOCK_SIZE]; block_count],
                fail_reads: [false; 2],
            }
        }
    }

    impl BlockDevice for MemoryDevice {
        fn block_count(&self) -> u64 {
            self.blocks.len() as u64
        }

        fn read_block(
            &mut self,
            block: u64,
            buffer: &mut [u8; BLOCK_SIZE],
        ) -> Result<(), DeviceError> {
            if self
                .fail_reads
                .get(block as usize)
                .copied()
                .unwrap_or(false)
            {
                return Err(DeviceError::Io);
            }
            let source = self
                .blocks
                .get(block as usize)
                .ok_or(DeviceError::OutOfRange)?;
            buffer.copy_from_slice(source);
            Ok(())
        }

        fn write_block(
            &mut self,
            block: u64,
            buffer: &[u8; BLOCK_SIZE],
        ) -> Result<(), DeviceError> {
            let destination = self
                .blocks
                .get_mut(block as usize)
                .ok_or(DeviceError::OutOfRange)?;
            destination.copy_from_slice(buffer);
            Ok(())
        }

        fn flush(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }
    }

    #[test]
    fn formats_and_mounts_a_volume() {
        let mut device = MemoryDevice::new(32);
        let volume_id = *b"celebron-volume1";
        format(&mut device, volume_id).unwrap();

        let mounted = mount(&mut device).unwrap();
        assert_eq!(mounted.superblock.total_blocks, 32);
        assert_eq!(mounted.superblock.root_block, NO_ROOT_BLOCK);
        assert_eq!(mounted.superblock.volume_id, volume_id);
        assert_eq!(mounted.active_superblock_block, 0);
    }

    #[test]
    fn mount_uses_the_valid_copy_when_the_other_is_corrupt() {
        let mut device = MemoryDevice::new(16);
        format(&mut device, [7; 16]).unwrap();
        device.blocks[0][0] ^= 0xFF;

        let mounted = mount(&mut device).unwrap();
        assert_eq!(mounted.active_superblock_block, 1);
    }

    #[test]
    fn mount_selects_the_newest_valid_copy() {
        let mut device = MemoryDevice::new(16);
        format(&mut device, [3; 16]).unwrap();
        let newer = Superblock {
            generation: 2,
            total_blocks: 16,
            root_block: 4,
            volume_id: [3; 16],
        };
        device.blocks[1] = newer.encode();

        let mounted = mount(&mut device).unwrap();
        assert_eq!(mounted.superblock.generation, 2);
        assert_eq!(mounted.superblock.root_block, 4);
        assert_eq!(mounted.active_superblock_block, 1);
    }

    #[test]
    fn commit_root_publishes_the_newest_copy_after_flush() {
        let mut device = MemoryDevice::new(16);
        format(&mut device, [5; 16]).unwrap();
        let mut mounted = mount(&mut device).unwrap();

        commit_root(&mut device, &mut mounted, 7).unwrap();

        assert_eq!(mounted.superblock.generation, 2);
        assert_eq!(mounted.superblock.root_block, 7);
        assert_eq!(mounted.active_superblock_block, 1);
        let recovered = mount(&mut device).unwrap();
        assert_eq!(recovered.superblock, mounted.superblock);
        assert_eq!(recovered.active_superblock_block, 1);
    }

    #[test]
    fn commit_root_rejects_reserved_and_out_of_range_blocks() {
        let mut device = MemoryDevice::new(16);
        format(&mut device, [6; 16]).unwrap();
        let mut mounted = mount(&mut device).unwrap();

        assert_eq!(
            commit_root(&mut device, &mut mounted, FIRST_DATA_BLOCK - 1),
            Err(FsError::InvalidSuperblock)
        );
        assert_eq!(
            commit_root(&mut device, &mut mounted, 16),
            Err(FsError::InvalidSuperblock)
        );
    }

    #[test]
    fn format_rejects_devices_without_data_blocks() {
        let mut device = MemoryDevice::new(2);
        assert_eq!(format(&mut device, [0; 16]), Err(FsError::DeviceTooSmall));
    }

    #[test]
    fn mount_rejects_a_volume_larger_than_the_device() {
        let mut device = MemoryDevice::new(16);
        let superblock = Superblock {
            generation: 1,
            total_blocks: 32,
            root_block: NO_ROOT_BLOCK,
            volume_id: [1; 16],
        }
        .encode();
        device.blocks[0] = superblock;
        device.blocks[1] = superblock;

        assert_eq!(mount(&mut device), Err(FsError::VolumeLargerThanDevice));
    }

    #[test]
    fn decode_rejects_out_of_range_roots() {
        let mut block = Superblock {
            generation: 1,
            total_blocks: 8,
            root_block: 8,
            volume_id: [0; 16],
        }
        .encode();
        let checksum = crc32(&block[..CHECKSUM_OFFSET]);
        block[CHECKSUM_OFFSET..].copy_from_slice(&checksum.to_le_bytes());

        assert_eq!(Superblock::decode(&block), Err(FsError::InvalidSuperblock));
    }
}
