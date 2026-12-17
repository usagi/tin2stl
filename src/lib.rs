//! Zero-dependency TIN (Triangulated Irregular Network) to Binary/ASCII STL converter library
//! with double-precision (`f64`) GIS coordinate recentering and watertight 3D-printable solid extrusion.
//!
//! ## Key Capabilities
//!
//! 1. **Auto-Detected TIN & Surface Formats ([`parse_tin_str`], [`parse_tin_reader`])**:
//!    - **9-Column Triangle TIN** (`x1 y1 z1 x2 y2 z2 x3 y3 z3`, separated by spaces, tabs, or commas)
//!    - **AQUAVEO ASCII `.tin`** (`TIN` / `BEGT` / `VERT` / `TRI` / `ENDT`, standard in hydrology & civil engineering)
//!    - **Geomview `OFF`** (`OFF` header + vertex/face tables)
//!    - **Wavefront `OBJ`** (`v` + `f` subset)
//! 2. **GIS-Grade `f64` Coordinate Transformation ([`TinMesh::apply_transform`])**:
//!    - Parses and shifts coordinates in full `f64` before emitting `f32` STL facets, avoiding single-precision
//!      jitter on UTM / JGD2011 / Plane-Rectangular surveying coordinates (`center_xy`, `zero_min_z`, `scale`, `z_scale`).
//! 3. **Watertight 3D-Printable Terrain Base Extrusion ([`TinMesh::extrude_solid_base`])**:
//!    - Converts an open zero-thickness 2.5D TIN surface into an outward-oriented, closed 2-manifold solid block
//!      (top terrain + vertical perimeter/hole walls + flat base) ready for 3D printer slicers.
//! 4. **Binary & Spec-Compliant ASCII STL Codecs ([`write_stl`], [`encode_stl`], [`parse_stl_bytes`])**:
//!    - Compact little-endian Binary STL (`50 bytes/triangle`) and `solid`..`endsolid` ASCII STL with NaN-safe normals.
//!
//! ## Quick Example
//!
//! ```rust
//! use tin2stl::{StlFormat, TransformOptions, encode_stl, parse_stl_bytes, parse_tin_str};
//!
//! let tin = "\
//! // 2-triangle 10m x 10m terrain patch
//! 0.0 0.0 2.0  10.0 0.0 3.0  0.0 10.0 4.0
//! 10.0 0.0 3.0  10.0 10.0 5.0  0.0 10.0 4.0
//! ";
//!
//! let mut mesh = parse_tin_str(tin).unwrap();
//! mesh.apply_transform(&TransformOptions {
//!     center_xy: true,
//!     zero_min_z: true,
//!     extrude_base_thickness: Some(2.0),
//!     ..TransformOptions::default()
//! })
//! .unwrap();
//!
//! assert!(mesh.is_watertight_manifold());
//! assert!(mesh.signed_volume() > 0.0);
//!
//! let stl_bytes = encode_stl(&mesh, StlFormat::Binary, "terrain_patch").unwrap();
//! let roundtrip = parse_stl_bytes(&stl_bytes).unwrap();
//! assert_eq!(roundtrip.len(), mesh.len());
//! ```

pub mod error;
pub mod mesh;
pub mod parser;
pub mod stl;

pub use crate::{
	error::TinError,
	mesh::{BoundingBox, TinMesh, TransformOptions, TransformStats, Triangle, Vec3},
	parser::{TinFormat, detect_tin_format, parse_tin_reader, parse_tin_str},
	stl::{StlFormat, encode_stl, parse_stl_bytes, write_stl, write_stl_ascii, write_stl_binary},
};
