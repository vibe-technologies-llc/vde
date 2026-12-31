pub const MACROBLOCK: usize = 16;
pub const HALF: usize = MACROBLOCK / 2;

#[derive(Clone, Copy, Debug)]
pub struct Nv12<'a> {
    pub luma: &'a [u8],
    pub chroma: &'a [u8],
}

#[derive(Clone, Debug, Default)]
pub struct Canvas {
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

impl Canvas {
    pub fn blank(width: usize, height: usize) -> Self {
        Self {
            y: vec![0; width * height],
            u: vec![128; width * height / 4],
            v: vec![128; width * height / 4],
        }
    }
}

pub const fn coded_side(side: i32) -> i32 {
    let block = MACROBLOCK as i32;

    (side + block - 1) / block * block
}

#[inline]
pub fn block_at<const N: usize>(plane: &[u8], stride: usize, x: usize, y: usize) -> [[u8; N]; N] {
    let mut block = [[0; N]; N];

    for (row, into) in block.iter_mut().enumerate() {
        into.copy_from_slice(&plane[(y + row) * stride + x..][..N]);
    }

    block
}

#[inline]
pub fn put_block<const N: usize>(
    plane: &mut [u8],
    stride: usize,
    x: usize,
    y: usize,
    block: &[[u8; N]; N],
) {
    for (row, from) in block.iter().enumerate() {
        plane[(y + row) * stride + x..][..N].copy_from_slice(from);
    }
}

#[inline]
pub fn difference<const N: usize>(one: &[[u8; N]; N], other: &[[u8; N]; N]) -> u32 {
    one.iter()
        .zip(other)
        .map(|(one, other)| {
            one.iter()
                .zip(other)
                .map(|(one, other)| u32::from(one.abs_diff(*other)))
                .sum::<u32>()
        })
        .sum()
}
