//! Any bytes as a MAT v5/v7 file: the header, elements (compressed or not), matrices and 1×1 structs, then the arrays
//! the import step offers. Errors are fine; panics, hangs and runaway allocations are not.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok((vars, mut skipped)) = tlmbench_decode::arrays::read_mat5(data) {
        for (a, values) in tlmbench_decode::arrays::columns_of(vars, &mut skipped) {
            assert_eq!(a.len, values.len(), "{}", a.name);
        }
    }
});
