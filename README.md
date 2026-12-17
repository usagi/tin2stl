[![github]](https://github.com/usagi/tin2stl)&ensp;[![crates-io]](https://crates.io/crates/tin2stl)&ensp;[![docs-rs]](https://docs.rs/tin2stl)&ensp;[![ci]](https://github.com/usagi/tin2stl/actions/workflows/ci.yml)

[github]: https://img.shields.io/badge/github-8da0cb?style=for-the-badge&labelColor=555555&logo=github
[crates-io]: https://img.shields.io/badge/crates.io-fc8d62?style=for-the-badge&labelColor=555555&logo=rust
[docs-rs]: https://img.shields.io/badge/docs.rs-66c2a5?style=for-the-badge&labelColor=555555&logo=docs.rs
[ci]: https://img.shields.io/github/actions/workflow/status/usagi/tin2stl/ci.yml?style=for-the-badge&labelColor=555555&logo=githubactions&label=CI

[**日本語ドキュメント (README.ja.md)**](README.ja.md)

# `tin2stl`

**Zero-dependency TIN (Triangulated Irregular Network) to Binary/ASCII STL converter (CLI & Rust library) with `f64` GIS coordinate recentering and watertight 3D-printable solid extrusion.**

---

## Highlights (`v2.0`)

- **Zero External Dependencies & `#![forbid(unsafe_code)]`**: Pure `std` Rust library + CLI binary; compiles in under a second.
- **Compact Binary STL & Spec-Compliant ASCII STL**:
  - Emits compact little-endian **Binary STL** (`50 bytes/triangle`) by default (~5× smaller and ~20× faster to slice than ASCII), or human-readable `solid ... endsolid` **ASCII STL** with `-a` / `--ascii`.
  - Automatically filters zero-area degenerate triangles and guards against `NaN` normals.
- **3D-Printable Watertight Terrain Extrusion (`-e` / `--extrude-base <THICKNESS>`)**:
  - A raw GIS TIN is an open zero-thickness sheet that 3D printer slicers cannot print directly. `--extrude-base 2.0` extracts all exterior and interior-hole boundary half-edges and constructs outward-oriented vertical walls + a flat base, producing a **100% watertight 2-manifold solid STL** ready for Bambu Studio, PrusaSlicer, or Cura.
- **GIS-Grade `f64` Precision & Coordinate Transforms**:
  - Parses and shifts coordinates in full `f64` (`--center`, `--zero-z`, `--scale`, `--z-scale`) *before* converting to `f32` STL facets—eliminating single-precision quantization jitter on large UTM, JGD2011, or State-Plane coordinates.
- **4 Auto-Detected TIN / Surface Formats**:
  1. **9-Column Triangle TIN** (`x1 y1 z1 x2 y2 z2 x3 y3 z3`, separated by spaces, tabs, or commas; supports `#`, `//`, `;` comments)
  2. **AQUAVEO ASCII `.tin`** (`TIN` / `BEGT` / `VERT` / `TRI` / `ENDT`, widely used in civil engineering & hydrology)
  3. **Geomview `OFF`** (`OFF` header + vertex/face tables, including polygon fan-triangulation)
  4. **Wavefront `OBJ`** (`v` + `f` subset)
- **Windows Explorer Multi-File Drag-and-Drop + Unix Pipes**:
  - Drop one or multiple `.tin` files onto `tin2stl.exe` in Windows Explorer to generate `<file>.tin.stl` alongside each file, or pipe `stdin` → `stdout` via `tin2stl - -o -`.

---

## Installation

```sh
cargo install tin2stl
```

As a Rust library:

```toml
[dependencies]
tin2stl = "2.0"
```

---

## CLI Usage

```text
USAGE:
    tin2stl [OPTIONS] <INPUT.tin>...
    tin2stl [OPTIONS] - [-o <OUTPUT.stl>]

OPTIONS:
    -o, --out <PATH>               Output STL path (`-` for stdout; defaults to `<INPUT>.stl`)
    -b, --binary                   Emit compact Binary STL (default)
    -a, --ascii                    Emit human-readable ASCII STL (`solid ... endsolid`)
    -n, --name <NAME>              Solid name / STL header label (defaults to input file stem)
    -c, --center                   Center horizontal `(X, Y)` midpoint to `(0, 0)` in f64 precision
        --zero-z                   Shift vertical `Z` so `min_z` becomes `0.0`
    -s, --scale <FACTOR>           Uniform `(X, Y, Z)` scale factor (default: `1.0`)
    -z, --z-scale <FACTOR>         Vertical `Z` exaggeration multiplier (default: `1.0`)
        --orient-up                Flip triangles with `normal.z < 0` so all faces point `+Z`
    -e, --extrude-base <THICKNESS> Extrude open 2.5D terrain into a watertight 3D-printable solid
        --keep-degenerate          Keep zero-area degenerate triangles instead of filtering them
    -q, --quiet                    Suppress summary diagnostics on stderr
    -h, --help                     Print help information
    -V, --version                  Print version information
```

### Practical Examples

```sh
# 1. Simple conversion (creates `terrain.tin.stl` in Binary STL):
tin2stl terrain.tin

# 2. Prepare a GIS UTM terrain TIN for 3D printing:
#    Recenter XY in f64, zero min-Z, scale meters -> 1:10000 mm (0.1), 2x vertical relief, 2mm solid base!
tin2stl survey_utm.tin --center --zero-z --scale 0.1 --z-scale 2.0 --extrude-base 2.0 -o print_ready.stl

# 3. Emit human-readable ASCII STL:
tin2stl terrain.tin --ascii -o terrain_ascii.stl
```

---

## Library Usage

```rust
use tin2stl::{StlFormat, TransformOptions, encode_stl, parse_tin_str};

fn main() -> Result<(), tin2stl::TinError> {
	let tin = "\
	0.0 0.0 1.5  10.0 0.0 2.0  0.0 10.0 2.5
	10.0 0.0 2.0  10.0 10.0 3.5  0.0 10.0 2.5
	";

	let mut mesh = parse_tin_str(tin)?;
	mesh.apply_transform(&TransformOptions {
		center_xy: true,
		zero_min_z: true,
		extrude_base_thickness: Some(2.0),
		..TransformOptions::default()
	})?;

	assert!(mesh.is_watertight_manifold());
	let binary_stl = encode_stl(&mesh, StlFormat::Binary, "sample_terrain")?;
	std::fs::write("sample_terrain.stl", binary_stl)?;
	Ok(())
}
```

---

## Input TIN Format Examples

### 1. 9-Column Triangle TIN (Whitespace or CSV)

Each line defines 1 triangle with 3 `(x, y, z)` vertices (`9` numbers per line):

```text
# x1  y1  z1    x2   y2   z2    x3   y3   z3
0.0  0.0 1.0   1.0  0.0  1.0   0.0  1.0  1.0
1.0  0.0 1.0   1.0  1.0  1.0   0.0  1.0  1.0
```

### 2. AQUAVEO ASCII `.tin`

```text
TIN
BEGT
TNAM sample
VERT 4
0.0 0.0 10.0
10.0 0.0 12.0
10.0 10.0 15.0
0.0 10.0 11.0
TRI 2
1 2 3
1 3 4
ENDT
```

---

## License

- [MIT](LICENSE) © [USAGI.NETWORK / Usagi Ito](https://usagi.network/)
