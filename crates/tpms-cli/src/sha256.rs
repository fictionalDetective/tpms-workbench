// SPDX-License-Identifier: Apache-2.0

//! Dependency-free SHA-256 for the CLI statistics report (FIPS 180-4).

const INITIAL_HASH: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

const ROUND_CONSTANTS: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

fn hex_digit(nibble: u8) -> char {
    if nibble < 10 {
        char::from(b'0' + nibble)
    } else {
        char::from(b'a' + (nibble - 10))
    }
}

fn compress(hash: &mut [u32; 8], block: &[u8; 64]) {
    let mut schedule = [0_u32; 64];
    let (words, _) = block.as_chunks::<4>();
    for (slot, bytes) in schedule.iter_mut().zip(words) {
        *slot = u32::from_be_bytes(*bytes);
    }
    for index in 16..64 {
        let word_15 = schedule.get(index - 15).copied().unwrap_or(0);
        let word_2 = schedule.get(index - 2).copied().unwrap_or(0);
        let word_16 = schedule.get(index - 16).copied().unwrap_or(0);
        let word_7 = schedule.get(index - 7).copied().unwrap_or(0);
        let sigma_0 = word_15.rotate_right(7) ^ word_15.rotate_right(18) ^ (word_15 >> 3);
        let sigma_1 = word_2.rotate_right(17) ^ word_2.rotate_right(19) ^ (word_2 >> 10);
        let expanded = word_16
            .wrapping_add(sigma_0)
            .wrapping_add(word_7)
            .wrapping_add(sigma_1);
        if let Some(slot) = schedule.get_mut(index) {
            *slot = expanded;
        }
    }

    let [
        mut state_a,
        mut state_b,
        mut state_c,
        mut state_d,
        mut state_e,
        mut state_f,
        mut state_g,
        mut state_h,
    ] = *hash;
    for (&constant, &word) in ROUND_CONSTANTS.iter().zip(schedule.iter()) {
        let sigma_1 = state_e.rotate_right(6) ^ state_e.rotate_right(11) ^ state_e.rotate_right(25);
        let choose = (state_e & state_f) ^ ((!state_e) & state_g);
        let temp_1 = state_h
            .wrapping_add(sigma_1)
            .wrapping_add(choose)
            .wrapping_add(constant)
            .wrapping_add(word);
        let sigma_0 = state_a.rotate_right(2) ^ state_a.rotate_right(13) ^ state_a.rotate_right(22);
        let majority = (state_a & state_b) ^ (state_a & state_c) ^ (state_b & state_c);
        let temp_2 = sigma_0.wrapping_add(majority);

        state_h = state_g;
        state_g = state_f;
        state_f = state_e;
        state_e = state_d.wrapping_add(temp_1);
        state_d = state_c;
        state_c = state_b;
        state_b = state_a;
        state_a = temp_1.wrapping_add(temp_2);
    }
    let working = [
        state_a, state_b, state_c, state_d, state_e, state_f, state_g, state_h,
    ];
    for (slot, value) in hash.iter_mut().zip(working) {
        *slot = slot.wrapping_add(value);
    }
}

/// Returns the lowercase hexadecimal SHA-256 digest of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut padded = Vec::with_capacity(data.len().saturating_add(72));
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    let bit_len = u64::try_from(data.len())
        .unwrap_or(u64::MAX)
        .wrapping_mul(8);
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut hash = INITIAL_HASH;
    let (blocks, _) = padded.as_chunks::<64>();
    for block in blocks {
        compress(&mut hash, block);
    }

    let mut output = String::with_capacity(64);
    for byte in hash.iter().flat_map(|word| word.to_be_bytes()) {
        output.push(hex_digit(byte >> 4));
        output.push(hex_digit(byte & 0x0f));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::sha256_hex;

    #[test]
    fn matches_fips_vectors_and_padding_boundaries() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            sha256_hex(b"a"),
            "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
        );
        let million_a = vec![b'a'; 1_000_000];
        assert_eq!(
            sha256_hex(&million_a),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn matches_padding_boundary_vectors() {
        let cases: &[(usize, &str)] = &[
            (
                55,
                "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318",
            ),
            (
                56,
                "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a",
            ),
            (
                64,
                "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb",
            ),
        ];
        for &(length, expected) in cases {
            assert_eq!(sha256_hex(&vec![b'a'; length]), expected, "length {length}");
        }
    }
}
