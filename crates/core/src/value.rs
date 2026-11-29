//! Sample value types a channel can hold, and access to a channel's samples.

/// A sample value. Comparisons follow the type's own order; NaN (floats only) is a missing sample.
pub trait Value: Copy + PartialOrd + Send + Sync + 'static {
    fn is_nan(self) -> bool;
    fn to_f32(self) -> f32;
    /// Exact for every type except 64-bit integers past 2^53.
    fn to_f64(self) -> f64;
    /// Values of this type as a [`Column`].
    fn column(values: Vec<Self>) -> Column;
}

/// A run of one channel's samples in their stored type (what exports write).
#[derive(Clone, Debug, PartialEq)]
pub enum Column {
    I8(Vec<i8>),
    I16(Vec<i16>),
    I32(Vec<i32>),
    I64(Vec<i64>),
    U8(Vec<u8>),
    U16(Vec<u16>),
    U32(Vec<u32>),
    U64(Vec<u64>),
    F32(Vec<f32>),
    F64(Vec<f64>),
}

impl Column {
    pub fn len(&self) -> usize {
        match self {
            Column::I8(v) => v.len(),
            Column::I16(v) => v.len(),
            Column::I32(v) => v.len(),
            Column::I64(v) => v.len(),
            Column::U8(v) => v.len(),
            Column::U16(v) => v.len(),
            Column::U32(v) => v.len(),
            Column::U64(v) => v.len(),
            Column::F32(v) => v.len(),
            Column::F64(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Value `i` as f64 (exact except for 64-bit integers past 2^53).
    pub fn get_f64(&self, i: usize) -> f64 {
        match self {
            Column::I8(v) => v[i].to_f64(),
            Column::I16(v) => v[i].to_f64(),
            Column::I32(v) => v[i].to_f64(),
            Column::I64(v) => v[i].to_f64(),
            Column::U8(v) => v[i].to_f64(),
            Column::U16(v) => v[i].to_f64(),
            Column::U32(v) => v[i].to_f64(),
            Column::U64(v) => v[i].to_f64(),
            Column::F32(v) => v[i].to_f64(),
            Column::F64(v) => v[i],
        }
    }

    /// Every value as f64, times `scale` plus `offset` (shown values).
    pub fn to_f64(&self, scale: f64, offset: f64) -> Vec<f64> {
        macro_rules! conv {
            ($v:expr) => {
                if scale == 1.0 && offset == 0.0 {
                    $v.iter().map(|&x| x as f64).collect()
                } else {
                    $v.iter().map(|&x| x as f64 * scale + offset).collect()
                }
            };
        }
        match self {
            Column::I8(v) => conv!(v),
            Column::I16(v) => conv!(v),
            Column::I32(v) => conv!(v),
            Column::I64(v) => conv!(v),
            Column::U8(v) => conv!(v),
            Column::U16(v) => conv!(v),
            Column::U32(v) => conv!(v),
            Column::U64(v) => conv!(v),
            Column::F32(v) => conv!(v),
            Column::F64(v) => conv!(v),
        }
    }
}

macro_rules! int_value {
    ($($t:ty => $c:ident),*) => {$(
        impl Value for $t {
            #[inline]
            fn is_nan(self) -> bool {
                false
            }
            #[inline]
            fn to_f32(self) -> f32 {
                self as f32
            }
            #[inline]
            fn to_f64(self) -> f64 {
                self as f64
            }
            fn column(values: Vec<Self>) -> Column {
                Column::$c(values)
            }
        }
    )*};
}

int_value!(i8 => I8, i16 => I16, i32 => I32, i64 => I64, u8 => U8, u16 => U16, u32 => U32, u64 => U64);

impl Value for f32 {
    #[inline]
    fn is_nan(self) -> bool {
        f32::is_nan(self)
    }
    #[inline]
    fn to_f32(self) -> f32 {
        self
    }
    #[inline]
    fn to_f64(self) -> f64 {
        self as f64
    }
    fn column(values: Vec<Self>) -> Column {
        Column::F32(values)
    }
}

impl Value for f64 {
    #[inline]
    fn is_nan(self) -> bool {
        f64::is_nan(self)
    }
    #[inline]
    fn to_f32(self) -> f32 {
        self as f32
    }
    #[inline]
    fn to_f64(self) -> f64 {
        self
    }
    fn column(values: Vec<Self>) -> Column {
        Column::F64(values)
    }
}

/// One channel's samples: a slice in memory, or a field read in place from records in a mapped file.
pub trait Samples: Sync {
    type Item: Value;

    fn len(&self) -> usize;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Sample `i` (`i < len()`).
    fn get(&self, i: usize) -> Self::Item;

    /// The samples as one slice, when they are stored that way (enables the vectorized paths).
    fn as_slice(&self) -> Option<&[Self::Item]> {
        None
    }

    /// Samples `start..end` as one slice, when they are stored that way.
    fn slice(&self, start: usize, end: usize) -> Option<&[Self::Item]> {
        self.as_slice().map(|s| &s[start..end])
    }

    /// Samples `start..end`, in order.
    fn range(
        &self,
        start: usize,
        end: usize,
    ) -> impl DoubleEndedIterator<Item = Self::Item> + ExactSizeIterator + Clone;
}

impl<V: Value> Samples for [V] {
    type Item = V;

    fn len(&self) -> usize {
        <[V]>::len(self)
    }

    #[inline]
    fn get(&self, i: usize) -> V {
        self[i]
    }

    fn as_slice(&self) -> Option<&[V]> {
        Some(self)
    }

    #[inline]
    fn range(&self, start: usize, end: usize) -> impl DoubleEndedIterator<Item = V> + ExactSizeIterator + Clone {
        self[start..end].iter().copied()
    }
}

impl<V: Value> Samples for Vec<V> {
    type Item = V;

    fn len(&self) -> usize {
        self.as_slice().len()
    }

    #[inline]
    fn get(&self, i: usize) -> V {
        self[i]
    }

    fn as_slice(&self) -> Option<&[V]> {
        Some(self)
    }

    #[inline]
    fn range(&self, start: usize, end: usize) -> impl DoubleEndedIterator<Item = V> + ExactSizeIterator + Clone {
        self[start..end].iter().copied()
    }
}

/// Samples `offset..offset + data.len()` of a channel held in a buffer (a block read from a file); only those
/// indexes may be asked for.
#[derive(Clone, Copy, Debug)]
pub struct Shifted<'a, V> {
    pub offset: usize,
    pub data: &'a [V],
}

impl<V: Value> Samples for Shifted<'_, V> {
    type Item = V;

    fn len(&self) -> usize {
        self.offset + self.data.len()
    }

    #[inline]
    fn get(&self, i: usize) -> V {
        self.data[i - self.offset]
    }

    fn slice(&self, start: usize, end: usize) -> Option<&[V]> {
        Some(&self.data[start - self.offset..end - self.offset])
    }

    #[inline]
    fn range(&self, start: usize, end: usize) -> impl DoubleEndedIterator<Item = V> + ExactSizeIterator + Clone {
        self.data[start - self.offset..end - self.offset].iter().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_reads_back_every_type_as_f64() {
        let cols = [
            Column::I8(vec![-3, 4]),
            Column::I16(vec![-300, 400]),
            Column::I32(vec![-70_000, 80_000]),
            Column::I64(vec![-5_000_000_000, 6_000_000_000]),
            Column::U8(vec![3, 255]),
            Column::U16(vec![300, 65_535]),
            Column::U32(vec![70_000, 4_000_000_000]),
            Column::U64(vec![5_000_000_000, 6_000_000_000]),
            Column::F32(vec![-1.5, 2.25]),
            Column::F64(vec![-0.1, 0.2]),
        ];
        let first = [-3.0, -300.0, -70_000.0, -5e9, 3.0, 300.0, 70_000.0, 5e9, -1.5, -0.1];
        let second = [4.0, 400.0, 80_000.0, 6e9, 255.0, 65_535.0, 4e9, 6e9, 2.25, 0.2];
        for (i, c) in cols.iter().enumerate() {
            assert_eq!((c.len(), c.is_empty()), (2, false), "{c:?}");
            assert_eq!((c.get_f64(0), c.get_f64(1)), (first[i], second[i]), "{c:?}");
            assert_eq!(c.to_f64(1.0, 0.0), vec![first[i], second[i]], "{c:?}");
            // shown = stored × scale + offset
            assert_eq!(c.to_f64(2.0, 1.0), vec![first[i] * 2.0 + 1.0, second[i] * 2.0 + 1.0], "{c:?}");
        }
        assert!(Column::I8(vec![]).is_empty() && Column::F64(vec![]).is_empty());
        // only a scale, only an offset
        assert_eq!(Column::U8(vec![1, 2]).to_f64(3.0, 0.0), vec![3.0, 6.0]);
        assert_eq!(Column::U8(vec![1, 2]).to_f64(1.0, -1.0), vec![0.0, 1.0]);
    }

    #[test]
    fn values_make_columns_of_their_own_type() {
        assert_eq!(i8::column(vec![1]), Column::I8(vec![1]));
        assert_eq!(i16::column(vec![1]), Column::I16(vec![1]));
        assert_eq!(i32::column(vec![1]), Column::I32(vec![1]));
        assert_eq!(i64::column(vec![1]), Column::I64(vec![1]));
        assert_eq!(u8::column(vec![1]), Column::U8(vec![1]));
        assert_eq!(u16::column(vec![1]), Column::U16(vec![1]));
        assert_eq!(u32::column(vec![1]), Column::U32(vec![1]));
        assert_eq!(u64::column(vec![1]), Column::U64(vec![1]));
        assert_eq!(f32::column(vec![1.5]), Column::F32(vec![1.5]));
        assert_eq!(f64::column(vec![1.5]), Column::F64(vec![1.5]));
    }

    #[test]
    fn only_floats_can_be_nan_and_conversions_keep_the_value() {
        assert!(Value::is_nan(f32::NAN) && Value::is_nan(f64::NAN));
        assert!(!Value::is_nan(1.0f32) && !Value::is_nan(1.0f64));
        assert!(!Value::is_nan(i16::MIN) && !Value::is_nan(u64::MAX));
        assert_eq!((200u8.to_f32(), (-5i32).to_f32(), 2.5f64.to_f32(), 1.25f32.to_f32()), (200.0, -5.0, 2.5, 1.25));
        assert_eq!((200u8.to_f64(), (-5i64).to_f64(), 1.25f32.to_f64(), 0.1f64.to_f64()), (200.0, -5.0, 1.25, 0.1));
        // 64-bit integers past 2^53 lose their low bits
        assert_eq!(((1u64 << 53) + 1).to_f64(), (1u64 << 53) as f64);
    }

    #[test]
    fn samples_in_memory_answer_by_index_slice_and_range() {
        let v = vec![1.0f32, 2.0, 3.0, 4.0];
        for (len, empty, got) in [
            (Samples::len(&v), Samples::is_empty(&v), Samples::get(&v, 2)),
            (Samples::len(&v[..]), Samples::is_empty(&v[..]), Samples::get(&v[..], 2)),
        ] {
            assert_eq!((len, empty, got), (4, false, 3.0));
        }
        let empty: Vec<f32> = Vec::new();
        assert!(Samples::is_empty(&empty) && Samples::is_empty(&empty[..]));
        assert_eq!(Samples::slice(&v, 1, 3), Some(&[2.0, 3.0][..]));
        assert_eq!(Samples::slice(&v[..], 1, 3), Some(&[2.0, 3.0][..]));
        assert_eq!(Samples::as_slice(&v), Some(&v[..]));
        assert_eq!(Samples::range(&v, 1, 4).collect::<Vec<_>>(), [2.0, 3.0, 4.0]);
        assert_eq!(Samples::range(&v[..], 0, 2).rev().collect::<Vec<_>>(), [2.0, 1.0]);
    }

    #[test]
    fn shifted_samples_answer_for_the_indexes_they_hold() {
        let data = [10u16, 20, 30];
        let s = Shifted { offset: 5, data: &data };
        // the length is the index one past the last held sample
        assert_eq!((Samples::len(&s), Samples::is_empty(&s)), (8, false));
        assert_eq!(Samples::get(&s, 5), 10);
        assert_eq!(Samples::get(&s, 7), 30);
        assert_eq!(Samples::slice(&s, 6, 8), Some(&[20u16, 30][..]));
        assert_eq!(Samples::as_slice(&s), None);
        assert_eq!(Samples::range(&s, 5, 8).rev().collect::<Vec<_>>(), [30, 20, 10]);
        let none: Shifted<u16> = Shifted { offset: 0, data: &[] };
        assert!(Samples::is_empty(&none));
    }
}
