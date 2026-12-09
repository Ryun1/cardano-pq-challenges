//// Small list and bytestring helpers shared by encode.ak and mldsa.ak (no stdlib).

use aiken/builtin

pub fn byte(s: ByteArray, i: Int) -> Int {
  builtin.index_bytearray(s, i)
}

pub fn slice(s: ByteArray, start: Int, len: Int) -> ByteArray {
  builtin.slice_bytearray(start, len, s)
}

pub fn length(s: ByteArray) -> Int {
  builtin.length_of_bytearray(s)
}

pub fn cat(a: ByteArray, b: ByteArray) -> ByteArray {
  builtin.append_bytearray(a, b)
}

/// x mod m, in [0, m)
pub fn modulo(x: Int, m: Int) -> Int {
  builtin.mod_integer(x, m)
}

/// floor(x / m)
pub fn div(x: Int, m: Int) -> Int {
  builtin.divide_integer(x, m)
}

pub fn append(xs: List<a>, ys: List<a>) -> List<a> {
  when xs is {
    [] -> ys
    [x, ..rest] -> [x, ..append(rest, ys)]
  }
}

pub fn drop(xs: List<a>, n: Int) -> List<a> {
  if n == 0 {
    xs
  } else {
    expect [_, ..rest] = xs
    drop(rest, n - 1)
  }
}

pub fn map(xs: List<a>, f: fn(a) -> b) -> List<b> {
  when xs is {
    [] -> []
    [x, ..rest] -> [f(x), ..map(rest, f)]
  }
}

pub fn map2(xs: List<a>, ys: List<b>, f: fn(a, b) -> c) -> List<c> {
  when xs is {
    [] -> []
    [x, ..xs_rest] -> {
      expect [y, ..ys_rest] = ys
      [f(x, y), ..map2(xs_rest, ys_rest, f)]
    }
  }
}

/// xs[i]
pub fn at(xs: List<a>, i: Int) -> a {
  expect [x, ..rest] = xs
  if i == 0 {
    x
  } else {
    at(rest, i - 1)
  }
}

/// xs with xs[i] <- v
pub fn set_at(xs: List<a>, i: Int, v: a) -> List<a> {
  expect [x, ..rest] = xs
  if i == 0 {
    [v, ..rest]
  } else {
    [x, ..set_at(rest, i - 1, v)]
  }
}

/// n zeros
pub fn zeros(n: Int) -> List<Int> {
  if n == 0 {
    []
  } else {
    [0, ..zeros(n - 1)]
  }
}
