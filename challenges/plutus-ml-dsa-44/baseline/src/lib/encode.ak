//// Bit packing and the ML-DSA-44 key and signature encodings (FIPS 204 sections 7.1-7.2),
//// written for clarity: bytes are turned into a list of bits and back, as the algorithms do.

use aiken/builtin
use util.{append, byte, cat, div, drop, length, modulo, slice, zeros}

// ---- ML-DSA-44 parameters used here (FIPS 204 Table 1) ----
const k = 4

const l = 4

const omega = 80

/// gamma1 = 2^17
const gamma1 = 131072

/// bitlen(x)
fn bitlen(x: Int) -> Int {
  if x == 0 {
    0
  } else {
    1 + bitlen(div(x, 2))
  }
}

/// Algorithm 9: IntegerToBits(x, alpha), least significant bit first.
pub fn integer_to_bits(x: Int, alpha: Int) -> List<Int> {
  if alpha == 0 {
    []
  } else {
    [modulo(x, 2), ..integer_to_bits(div(x, 2), alpha - 1)]
  }
}

/// Algorithm 10: BitsToInteger(y, alpha), on the first alpha bits of y.
pub fn bits_to_integer(y: List<Int>, alpha: Int) -> Int {
  if alpha == 0 {
    0
  } else {
    expect [bit, ..rest] = y
    bit + 2 * bits_to_integer(rest, alpha - 1)
  }
}

/// Algorithm 11: BitsToBytes(y).
pub fn bits_to_bytes(y: List<Int>) -> ByteArray {
  when y is {
    [] -> #""
    _ ->
      builtin.cons_bytearray(bits_to_integer(y, 8), bits_to_bytes(drop(y, 8)))
  }
}

/// Algorithm 12: BytesToBits(z).
pub fn bytes_to_bits(z: ByteArray) -> List<Int> {
  bytes_to_bits_from(z, 0)
}

fn bytes_to_bits_from(z: ByteArray, i: Int) -> List<Int> {
  if i == length(z) {
    []
  } else {
    append(integer_to_bits(byte(z, i), 8), bytes_to_bits_from(z, i + 1))
  }
}

/// Algorithm 16: SimpleBitPack(w, b).
pub fn simple_bit_pack(w: List<Int>, b: Int) -> ByteArray {
  bits_to_bytes(pack_bits(w, bitlen(b)))
}

fn pack_bits(w: List<Int>, c: Int) -> List<Int> {
  when w is {
    [] -> []
    [x, ..rest] -> append(integer_to_bits(x, c), pack_bits(rest, c))
  }
}

/// Algorithm 18: SimpleBitUnpack(v, b).
pub fn simple_bit_unpack(v: ByteArray, b: Int) -> List<Int> {
  unpack_bits(bytes_to_bits(v), bitlen(b), 0)
}

/// Algorithm 19: BitUnpack(v, a, b): w_i = b - BitsToInteger(z[i c .. i c + c), c).
pub fn bit_unpack(v: ByteArray, a: Int, b: Int) -> List<Int> {
  unpack_bits(bytes_to_bits(v), bitlen(a + b), b)
}

/// The coefficients read c bits at a time; offset 0 gives SimpleBitUnpack, b gives BitUnpack.
fn unpack_bits(z: List<Int>, c: Int, b: Int) -> List<Int> {
  when z is {
    [] -> []
    _ -> {
      let x = bits_to_integer(z, c)
      let w =
        if b == 0 {
          x
        } else {
          b - x
        }
      [w, ..unpack_bits(drop(z, c), c, b)]
    }
  }
}

/// Algorithm 21: HintBitUnpack(y), None for ⊥.
pub fn hint_bit_unpack(y: ByteArray) -> Option<List<List<Int>>> {
  hint_polys(y, 0, 0)
}

/// for i from 0 to k - 1, with Index carried along; then the zero-tail check.
fn hint_polys(y: ByteArray, i: Int, index: Int) -> Option<List<List<Int>>> {
  if i == k {
    // for i from Index to omega - 1: if y[i] != 0 then return ⊥
    if tail_is_zero(y, index) {
      Some([])
    } else {
      None
    }
  } else {
    let end = byte(y, omega + i)
    // if y[omega + i] < Index or y[omega + i] > omega then return ⊥
    if end < index || end > omega {
      None
    } else {
      // First <- Index
      when hint_indices(y, index, index, end, zeros(256)) is {
        None -> None
        Some(h_i) ->
          when hint_polys(y, i + 1, end) is {
            None -> None
            Some(rest) -> Some([h_i, ..rest])
          }
      }
    }
  }
}

/// while Index < y[omega + i]:
///   if Index > First and y[Index - 1] >= y[Index] then return ⊥
///   h[i]_{y[Index]} <- 1; Index <- Index + 1
fn hint_indices(
  y: ByteArray,
  first: Int,
  index: Int,
  end: Int,
  h: List<Int>,
) -> Option<List<Int>> {
  if index >= end {
    Some(h)
  } else if index > first && byte(y, index - 1) >= byte(y, index) {
    None
  } else {
    hint_indices(y, first, index + 1, end, util.set_at(h, byte(y, index), 1))
  }
}

fn tail_is_zero(y: ByteArray, i: Int) -> Bool {
  if i >= omega {
    True
  } else {
    byte(y, i) == 0 && tail_is_zero(y, i + 1)
  }
}

/// Algorithm 23: pkDecode(pk) = (rho, t1).
pub fn pk_decode(pk: ByteArray) -> (ByteArray, List<List<Int>>) {
  (slice(pk, 0, 32), pk_decode_t1(pk, 0))
}

/// t1[i] <- SimpleBitUnpack(z_i, 2^(bitlen(q - 1) - d) - 1), z_i = pk[32 + 320 i .. + 320)
fn pk_decode_t1(pk: ByteArray, i: Int) -> List<List<Int>> {
  if i == k {
    []
  } else {
    [
      simple_bit_unpack(slice(pk, 32 + 320 * i, 320), 1023),
      ..pk_decode_t1(pk, i + 1)
    ]
  }
}

/// Algorithm 27: sigDecode(sigma) = (c_tilde, z, h), with h = None for ⊥.
pub fn sig_decode(
  sigma: ByteArray,
) -> (ByteArray, List<List<Int>>, Option<List<List<Int>>>) {
  (
    slice(sigma, 0, 32),
    sig_decode_z(sigma, 0),
    hint_bit_unpack(slice(sigma, 32 + 32 * l * 18, omega + k)),
  )
}

/// z[i] <- BitUnpack(x_i, gamma1 - 1, gamma1), x_i = sigma[32 + 576 i .. + 576)
fn sig_decode_z(sigma: ByteArray, i: Int) -> List<List<Int>> {
  if i == l {
    []
  } else {
    [
      bit_unpack(slice(sigma, 32 + 576 * i, 576), gamma1 - 1, gamma1),
      ..sig_decode_z(sigma, i + 1)
    ]
  }
}

/// Algorithm 28: w1Encode(w1) = SimpleBitPack(w1[0], (q - 1) / (2 gamma2) - 1) || ...
pub fn w1_encode(w1: List<List<Int>>) -> ByteArray {
  when w1 is {
    [] -> #""
    [w, ..rest] -> cat(simple_bit_pack(w, 43), w1_encode(rest))
  }
}
