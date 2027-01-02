use std::ops::{AddAssign, Mul};

use crate::picture::PlaneView;

#[derive(Clone, Copy)]
pub(crate) enum Luma<'a> {
    Bytes(PlaneView<'a, u8>),
    Words(PlaneView<'a, u16>),
}

pub(crate) trait Sample: Copy + Send + Sync + Default {
    type Square: Copy + Default + AddAssign + Mul<Output = Self::Square> + From<u32> + Into<u64>;

    fn value(self, max: u32) -> u32;
}

impl Sample for u8 {
    type Square = u32;

    fn value(self, _max: u32) -> u32 {
        u32::from(self)
    }
}

impl Sample for u16 {
    type Square = u64;

    fn value(self, max: u32) -> u32 {
        u32::from(self).min(max)
    }
}

pub(crate) fn row<T>(view: PlaneView<'_, T>, y: usize, width: usize) -> &[T] {
    &view.data[y * view.stride..y * view.stride + width]
}

pub(crate) fn reflect(index: isize, len: usize) -> usize {
    let last = len as isize - 1;
    let index = index.abs();

    (if index > last {
        2 * last - index
    } else {
        index
    }) as usize
}
