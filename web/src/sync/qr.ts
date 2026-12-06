interface BlockGroup {
  count: number;
  data: number;
}

interface VersionSpec {
  version: number;
  data_bytes: number;
  ec_per_block: number;
  groups: readonly BlockGroup[];
  alignments: readonly number[];
}

function version_info_bits(version: number): number {
  if (version < 7) return 0;
  let remainder = version << 12;
  for (let bit = 17; bit >= 12; bit -= 1) {
    if ((remainder >>> bit) & 1) remainder ^= 0x1f25 << (bit - 12);
  }
  return (version << 12) | remainder;
}

const VERSIONS: readonly VersionSpec[] = [
  { version: 1, data_bytes: 19, ec_per_block: 7, groups: [{ count: 1, data: 19 }], alignments: [] },
  { version: 2, data_bytes: 34, ec_per_block: 10, groups: [{ count: 1, data: 34 }], alignments: [6, 18] },
  { version: 3, data_bytes: 55, ec_per_block: 15, groups: [{ count: 1, data: 55 }], alignments: [6, 22] },
  { version: 4, data_bytes: 80, ec_per_block: 20, groups: [{ count: 1, data: 80 }], alignments: [6, 26] },
  { version: 5, data_bytes: 108, ec_per_block: 26, groups: [{ count: 1, data: 108 }], alignments: [6, 30] },
  { version: 6, data_bytes: 136, ec_per_block: 18, groups: [{ count: 2, data: 68 }], alignments: [6, 34] },
  { version: 7, data_bytes: 156, ec_per_block: 20, groups: [{ count: 2, data: 78 }], alignments: [6, 22, 38] },
  { version: 8, data_bytes: 194, ec_per_block: 24, groups: [{ count: 2, data: 97 }], alignments: [6, 24, 42] },
  { version: 9, data_bytes: 232, ec_per_block: 30, groups: [{ count: 2, data: 116 }], alignments: [6, 26, 46] },
  { version: 10, data_bytes: 274, ec_per_block: 18, groups: [{ count: 2, data: 68 }, { count: 2, data: 69 }], alignments: [6, 28, 50] },
  { version: 11, data_bytes: 324, ec_per_block: 20, groups: [{ count: 4, data: 81 }], alignments: [6, 30, 54] },
  { version: 12, data_bytes: 370, ec_per_block: 24, groups: [{ count: 2, data: 92 }, { count: 2, data: 93 }], alignments: [6, 32, 58] },
  { version: 13, data_bytes: 428, ec_per_block: 26, groups: [{ count: 4, data: 107 }], alignments: [6, 34, 62] },
  { version: 14, data_bytes: 461, ec_per_block: 30, groups: [{ count: 3, data: 115 }, { count: 1, data: 116 }], alignments: [6, 26, 46, 66] },
  { version: 15, data_bytes: 523, ec_per_block: 22, groups: [{ count: 5, data: 87 }, { count: 1, data: 88 }], alignments: [6, 26, 48, 70] },
  { version: 16, data_bytes: 589, ec_per_block: 24, groups: [{ count: 5, data: 98 }, { count: 1, data: 99 }], alignments: [6, 26, 50, 74] },
];

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);

let gf_value = 1;
for (let i = 0; i < 255; i += 1) {
  GF_EXP[i] = gf_value;
  GF_LOG[gf_value] = i;
  gf_value <<= 1;
  if (gf_value & 0x100) gf_value ^= 0x11d;
}
for (let i = 255; i < 512; i += 1) GF_EXP[i] = GF_EXP[i - 255]!;

function gf_mul(a: number, b: number): number {
  if (a === 0 || b === 0) return 0;
  return GF_EXP[GF_LOG[a]! + GF_LOG[b]!]!;
}

function rs_generator(degree: number): Uint8Array {
  let poly = new Uint8Array([1]);
  for (let i = 0; i < degree; i += 1) {
    const next = new Uint8Array(poly.length + 1);
    const factor = GF_EXP[i]!;
    for (let j = 0; j < poly.length; j += 1) {
      next[j] = (next[j] ?? 0) ^ poly[j]!;
      next[j + 1] = (next[j + 1] ?? 0) ^ gf_mul(poly[j]!, factor);
    }
    poly = next;
  }
  return poly;
}

function rs_remainder(data: Uint8Array, ec_count: number): Uint8Array {
  const gen = rs_generator(ec_count);
  const out = new Uint8Array(ec_count);
  for (let i = 0; i < data.length; i += 1) {
    const factor = data[i]! ^ out[0]!;
    out.copyWithin(0, 1);
    out[ec_count - 1] = 0;
    if (factor !== 0) {
      for (let j = 0; j < ec_count; j += 1) {
        out[j] = (out[j] ?? 0) ^ gf_mul(gen[j + 1]!, factor);
      }
    }
  }
  return out;
}

function choose_version(byte_length: number): VersionSpec {
  for (const spec of VERSIONS) {
    const count_bits = spec.version >= 10 ? 16 : 8;
    const needed_bytes = Math.ceil((4 + count_bits + byte_length * 8) / 8);
    if (needed_bytes <= spec.data_bytes) return spec;
  }
  throw new Error('QR payload exceeds supported length.');
}

function encode_data_codewords(bytes: Uint8Array, spec: VersionSpec): Uint8Array {
  const bits: number[] = [];
  const push_bits = (value: number, count: number) => {
    for (let i = count - 1; i >= 0; i -= 1) bits.push((value >>> i) & 1);
  };

  push_bits(0b0100, 4);
  push_bits(bytes.length, spec.version >= 10 ? 16 : 8);
  for (const byte of bytes) push_bits(byte, 8);

  const capacity_bits = spec.data_bytes * 8;
  const terminator = Math.min(4, capacity_bits - bits.length);
  for (let i = 0; i < terminator; i += 1) bits.push(0);
  while (bits.length % 8 !== 0) bits.push(0);

  const out = new Uint8Array(spec.data_bytes);
  let byte_index = 0;
  for (let i = 0; i < bits.length; i += 8) {
    let value = 0;
    for (let b = 0; b < 8; b += 1) value = (value << 1) | bits[i + b]!;
    out[byte_index] = value;
    byte_index += 1;
  }

  let pad_toggle = false;
  while (byte_index < spec.data_bytes) {
    out[byte_index] = pad_toggle ? 0x11 : 0xec;
    pad_toggle = !pad_toggle;
    byte_index += 1;
  }
  return out;
}

function interleave_blocks(data: Uint8Array, spec: VersionSpec): Uint8Array {
  const data_blocks: Uint8Array[] = [];
  const ec_blocks: Uint8Array[] = [];
  let offset = 0;

  for (const group of spec.groups) {
    for (let i = 0; i < group.count; i += 1) {
      const slice = data.subarray(offset, offset + group.data);
      data_blocks.push(slice);
      ec_blocks.push(rs_remainder(slice, spec.ec_per_block));
      offset += group.data;
    }
  }

  const max_data = Math.max(...data_blocks.map(block => block.length));
  const total = data.length + ec_blocks.length * spec.ec_per_block;
  const result = new Uint8Array(total);
  let pos = 0;

  for (let i = 0; i < max_data; i += 1) {
    for (const block of data_blocks) {
      if (i < block.length) {
        result[pos] = block[i]!;
        pos += 1;
      }
    }
  }
  for (let i = 0; i < spec.ec_per_block; i += 1) {
    for (const block of ec_blocks) {
      result[pos] = block[i]!;
      pos += 1;
    }
  }
  return result;
}

function format_bits(mask: number): number {
  const data = (0b01 << 3) | mask;
  let rem = data << 10;
  for (let i = 14; i >= 10; i -= 1) {
    if ((rem >>> i) & 1) rem ^= 0x537 << (i - 10);
  }
  return ((data << 10) | rem) ^ 0x5412;
}

function mask_predicate(mask: number, row: number, col: number): boolean {
  switch (mask) {
    case 0: return (row + col) % 2 === 0;
    case 1: return row % 2 === 0;
    case 2: return col % 3 === 0;
    case 3: return (row + col) % 3 === 0;
    case 4: return (Math.floor(row / 2) + Math.floor(col / 3)) % 2 === 0;
    case 5: return ((row * col) % 2) + ((row * col) % 3) === 0;
    case 6: return (((row * col) % 2) + ((row * col) % 3)) % 2 === 0;
    default: return (((row + col) % 2) + ((row * col) % 3)) % 2 === 0;
  }
}

function build_base_grid(spec: VersionSpec): { modules: boolean[][]; fixed: boolean[][] } {
  const size = 17 + spec.version * 4;
  const modules = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  const fixed = Array.from({ length: size }, () => Array<boolean>(size).fill(false));

  const set_fixed = (row: number, col: number, dark: boolean) => {
    if (row < 0 || col < 0 || row >= size || col >= size) return;
    modules[row]![col] = dark;
    fixed[row]![col] = true;
  };

  const place_finder = (top: number, left: number) => {
    for (let r = -1; r <= 7; r += 1) {
      for (let c = -1; c <= 7; c += 1) {
        const inside = r >= 0 && r <= 6 && c >= 0 && c <= 6;
        const border = r === 0 || r === 6 || c === 0 || c === 6;
        const center = r >= 2 && r <= 4 && c >= 2 && c <= 4;
        set_fixed(top + r, left + c, inside && (border || center));
      }
    }
  };

  place_finder(0, 0);
  place_finder(0, size - 7);
  place_finder(size - 7, 0);

  for (let i = 8; i < size - 8; i += 1) {
    set_fixed(6, i, i % 2 === 0);
    set_fixed(i, 6, i % 2 === 0);
  }

  for (const r of spec.alignments) {
    for (const c of spec.alignments) {
      if (fixed[r]![c]) continue;
      for (let dr = -2; dr <= 2; dr += 1) {
        for (let dc = -2; dc <= 2; dc += 1) {
          const dist = Math.max(Math.abs(dr), Math.abs(dc));
          set_fixed(r + dr, c + dc, dist !== 1);
        }
      }
    }
  }

  set_fixed(size - 8, 8, true);

  for (let i = 0; i < 9; i += 1) {
    if (i !== 6) {
      fixed[8]![i] = true;
      fixed[i]![8] = true;
    }
  }
  for (let i = 0; i < 8; i += 1) {
    fixed[8]![size - 1 - i] = true;
    fixed[size - 1 - i]![8] = true;
  }

  const bits = version_info_bits(spec.version);
  if (bits !== 0) {
    for (let i = 0; i < 18; i += 1) {
      const dark = ((bits >>> i) & 1) === 1;
      const a = Math.floor(i / 3);
      const b = size - 11 + (i % 3);
      set_fixed(a, b, dark);
      set_fixed(b, a, dark);
    }
  }

  return { modules, fixed };
}

function write_format(modules: boolean[][], mask: number) {
  const size = modules.length;
  const bits = format_bits(mask);
  const bit = (i: number) => ((bits >>> i) & 1) === 1;

  for (let i = 0; i <= 5; i += 1) modules[8]![i] = bit(14 - i);
  modules[8]![7] = bit(8);
  modules[8]![8] = bit(7);
  modules[7]![8] = bit(6);
  for (let i = 0; i <= 5; i += 1) modules[5 - i]![8] = bit(5 - i);

  for (let i = 0; i < 8; i += 1) modules[8]![size - 1 - i] = bit(i);
  for (let i = 0; i < 7; i += 1) modules[size - 7 + i]![8] = bit(14 - i);
}

function place_codewords(base: boolean[][], fixed: boolean[][], codewords: Uint8Array, mask: number): boolean[][] {
  const size = base.length;
  const grid = base.map(row => [...row]);
  let bit_index = 0;
  const total_bits = codewords.length * 8;
  let upward = true;

  for (let col = size - 1; col >= 1; col -= 2) {
    if (col === 6) col -= 1;
    for (let step = 0; step < size; step += 1) {
      const row = upward ? size - 1 - step : step;
      for (let dx = 0; dx < 2; dx += 1) {
        const c = col - dx;
        if (fixed[row]![c]) continue;
        let dark = false;
        if (bit_index < total_bits) {
          const byte = codewords[bit_index >>> 3]!;
          dark = ((byte >>> (7 - (bit_index & 7))) & 1) === 1;
          bit_index += 1;
        }
        if (mask_predicate(mask, row, c)) dark = !dark;
        grid[row]![c] = dark;
      }
    }
    upward = !upward;
  }

  write_format(grid, mask);
  return grid;
}

function penalty_score(grid: boolean[][]): number {
  const size = grid.length;
  let score = 0;

  for (let r = 0; r < size; r += 1) {
    let run_row = 1;
    let run_col = 1;
    for (let c = 1; c < size; c += 1) {
      if (grid[r]![c] === grid[r]![c - 1]) run_row += 1;
      else {
        if (run_row >= 5) score += 3 + (run_row - 5);
        run_row = 1;
      }
      if (grid[c]![r] === grid[c - 1]![r]) run_col += 1;
      else {
        if (run_col >= 5) score += 3 + (run_col - 5);
        run_col = 1;
      }
    }
    if (run_row >= 5) score += 3 + (run_row - 5);
    if (run_col >= 5) score += 3 + (run_col - 5);
  }

  let dark_count = 0;
  for (let r = 0; r < size; r += 1) {
    for (let c = 0; c < size; c += 1) {
      if (grid[r]![c]) dark_count += 1;
      if (r + 1 < size && c + 1 < size) {
        const value = grid[r]![c];
        if (value === grid[r]![c + 1] && value === grid[r + 1]![c] && value === grid[r + 1]![c + 1]) score += 3;
      }
    }
  }

  const ratio = Math.abs((dark_count * 100) / (size * size) - 50);
  score += Math.floor(ratio / 5) * 10;
  return score;
}

export function encode_qr(text: string): boolean[][] {
  const bytes = new TextEncoder().encode(text);
  const spec = choose_version(bytes.length);
  const data = encode_data_codewords(bytes, spec);
  const codewords = interleave_blocks(data, spec);
  const { modules, fixed } = build_base_grid(spec);

  let best: boolean[][] | null = null;
  let best_score = Number.POSITIVE_INFINITY;
  for (let mask = 0; mask < 8; mask += 1) {
    const candidate = place_codewords(modules, fixed, codewords, mask);
    const score = penalty_score(candidate);
    if (score < best_score) {
      best_score = score;
      best = candidate;
    }
  }
  return best!;
}

export function qr_svg_path(matrix: readonly (readonly boolean[])[], quiet_zone = 4): string {
  const parts: string[] = [];
  for (let r = 0; r < matrix.length; r += 1) {
    const row = matrix[r]!;
    for (let c = 0; c < row.length; c += 1) {
      if (!row[c]) continue;
      parts.push(`M${c + quiet_zone} ${r + quiet_zone}h1v1h-1z`);
    }
  }
  return parts.join('');
}
