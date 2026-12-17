//! High-throughput Binary STL and spec-compliant ASCII STL encoders and decoders.

use std::io::{BufWriter, Write};

use crate::{
	error::TinError,
	mesh::{TinMesh, Triangle, Vec3},
};

/// Output STL encoding format.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StlFormat {
	/// Compact IEEE-754 little-endian Binary STL (`80-byte header + u32 count + 50 bytes/triangle`, default).
	#[default]
	Binary,
	/// Human-readable ASCII STL (`solid <name> ... endsolid <name>`).
	Ascii,
}

/// Writes `mesh` in `format` (`Binary` or `Ascii`) to `writer`.
///
/// # Errors
///
/// Returns [`TinError::Io`] or [`TinError::TooManyTriangles`].
pub fn write_stl<W: Write>(mesh: &TinMesh, format: StlFormat, solid_name: &str, writer: W) -> Result<(), TinError> {
	match format {
		StlFormat::Binary => write_stl_binary(mesh, solid_name, writer),
		StlFormat::Ascii => write_stl_ascii(mesh, solid_name, writer),
	}
}

/// Encodes `mesh` into an in-memory byte vector in `format`.
///
/// # Errors
///
/// Returns [`TinError::TooManyTriangles`] or [`TinError::Io`].
pub fn encode_stl(mesh: &TinMesh, format: StlFormat, solid_name: &str) -> Result<Vec<u8>, TinError> {
	let cap = match format {
		StlFormat::Binary => 84 + mesh.len() * 50,
		StlFormat::Ascii => 32 + mesh.len() * 180,
	};
	let mut buf = Vec::with_capacity(cap);
	write_stl(mesh, format, solid_name, &mut buf)?;
	Ok(buf)
}

/// Writes `mesh` as little-endian Binary STL (`80-byte header + u32 triangle count + 50-byte facets`).
///
/// Note: The 80-byte header never starts with `"solid "` so CAD/slicer auto-detectors unambiguously
/// recognize the stream as Binary STL.
///
/// # Errors
///
/// Returns [`TinError::TooManyTriangles`] if `mesh.len() > u32::MAX`, or [`TinError::Io`] on write failure.
pub fn write_stl_binary<W: Write>(mesh: &TinMesh, solid_name: &str, writer: W) -> Result<(), TinError> {
	let count_u32 = u32::try_from(mesh.len()).map_err(|_| TinError::TooManyTriangles(mesh.len()))?;
	let mut out = BufWriter::new(writer);

	let mut header = [0_u8; 80];
	let clean_name = sanitize_solid_name(solid_name);
	let label = format!("tin2stl v2.0.0 binary stl: {clean_name}");
	let label_bytes = label.as_bytes();
	let copy_len = label_bytes.len().min(header.len());
	header[..copy_len].copy_from_slice(&label_bytes[..copy_len]);

	out.write_all(&header)?;
	out.write_all(&count_u32.to_le_bytes())?;

	let mut record = [0_u8; 50];
	for tri in &mesh.triangles {
		let normal = tri.normal().to_f32_array();
		let v0 = tri.vertices[0].to_f32_array();
		let v1 = tri.vertices[1].to_f32_array();
		let v2 = tri.vertices[2].to_f32_array();

		let floats = [
			normal[0], normal[1], normal[2], v0[0], v0[1], v0[2], v1[0], v1[1], v1[2], v2[0], v2[1], v2[2],
		];
		for (idx, val) in floats.into_iter().enumerate() {
			let offset = idx * 4;
			record[offset..offset + 4].copy_from_slice(&val.to_le_bytes());
		}
		// Attribute byte count = 0u16 (`record[48..50]` remains `[0, 0]`)
		out.write_all(&record)?;
	}

	out.flush()?;
	Ok(())
}

/// Writes `mesh` as spec-compliant ASCII STL (`solid <name> ... endsolid <name>`).
///
/// # Errors
///
/// Returns [`TinError::Io`] on write failure.
pub fn write_stl_ascii<W: Write>(mesh: &TinMesh, solid_name: &str, writer: W) -> Result<(), TinError> {
	let mut out = BufWriter::new(writer);
	let name = sanitize_solid_name(solid_name);

	writeln!(out, "solid {name}")?;
	for tri in &mesh.triangles {
		let [nx, ny, nz] = tri.normal().to_f32_array();
		let [x0, y0, z0] = tri.vertices[0].to_f32_array();
		let [x1, y1, z1] = tri.vertices[1].to_f32_array();
		let [x2, y2, z2] = tri.vertices[2].to_f32_array();

		writeln!(out, "facet normal {nx} {ny} {nz}")?;
		writeln!(out, "  outer loop")?;
		writeln!(out, "    vertex {x0} {y0} {z0}")?;
		writeln!(out, "    vertex {x1} {y1} {z1}")?;
		writeln!(out, "    vertex {x2} {y2} {z2}")?;
		writeln!(out, "  endloop")?;
		writeln!(out, "endfacet")?;
	}
	writeln!(out, "endsolid {name}")?;
	out.flush()?;
	Ok(())
}

fn sanitize_solid_name(raw: &str) -> String {
	let trimmed = raw.trim();
	if trimmed.is_empty() {
		return String::from("tin");
	}
	trimmed
		.chars()
		.map(|c| {
			if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
				c
			} else {
				'_'
			}
		})
		.collect()
}

/// Auto-detects and parses either Binary STL or ASCII STL bytes back into a [`TinMesh`].
///
/// # Errors
///
/// Returns [`TinError::Syntax`] if the bytes are neither valid Binary STL nor valid ASCII STL.
pub fn parse_stl_bytes(bytes: &[u8]) -> Result<TinMesh, TinError> {
	// Check exact Binary STL byte length (`84 + 50 * count`) unless it clearly looks like ASCII STL.
	if bytes.len() >= 84 {
		let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
		let expected_len = 84_usize.saturating_add(count.saturating_mul(50));
		let starts_with_solid =
			bytes.starts_with(b"solid ") || bytes.starts_with(b"solid\t") || bytes.starts_with(b"solid\r") || bytes.starts_with(b"solid\n");
		if bytes.len() == expected_len && (!starts_with_solid || std::str::from_utf8(bytes).is_err()) {
			return parse_binary_stl_exact(bytes, count);
		}
	}

	if let Ok(text) = std::str::from_utf8(bytes)
		&& text.trim_start().starts_with("solid")
	{
		return parse_ascii_stl_str(text);
	}

	if bytes.len() >= 84 {
		let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
		if bytes.len() == 84_usize.saturating_add(count.saturating_mul(50)) {
			return parse_binary_stl_exact(bytes, count);
		}
	}

	Err(TinError::Syntax {
		line: 0,
		message: String::from("unrecognized or truncated STL payload"),
	})
}

fn parse_binary_stl_exact(bytes: &[u8], count: usize) -> Result<TinMesh, TinError> {
	let mut triangles = Vec::with_capacity(count);
	for i in 0..count {
		let base = 84 + i * 50;
		let read_f32 = |off: usize| -> Result<f64, TinError> {
			let b = [
				bytes[base + off],
				bytes[base + off + 1],
				bytes[base + off + 2],
				bytes[base + off + 3],
			];
			let v = f64::from(f32::from_le_bytes(b));
			if !v.is_finite() {
				return Err(TinError::Syntax {
					line: 0,
					message: format!("non-finite float in Binary STL facet #{i}"),
				});
			}
			Ok(v)
		};
		// Bytes 0..12 are the stored normal; bytes 12..48 are the 3 vertices.
		let v0 = Vec3::new(read_f32(12)?, read_f32(16)?, read_f32(20)?);
		let v1 = Vec3::new(read_f32(24)?, read_f32(28)?, read_f32(32)?);
		let v2 = Vec3::new(read_f32(36)?, read_f32(40)?, read_f32(44)?);
		triangles.push(Triangle::new(v0, v1, v2));
	}
	Ok(TinMesh::new(triangles))
}

fn parse_ascii_stl_str(text: &str) -> Result<TinMesh, TinError> {
	let mut triangles = Vec::new();
	let mut current_verts: Vec<Vec3> = Vec::with_capacity(3);

	for (idx, raw_line) in text.lines().enumerate() {
		let line_no = idx + 1;
		let line = raw_line.trim();
		if let Some(rest) = line.strip_prefix("vertex")
			&& rest.starts_with(char::is_whitespace)
		{
			let mut toks = rest.split_ascii_whitespace();
			let mut coords = [0.0_f64; 3];
			for slot in &mut coords {
				let raw = toks.next().ok_or_else(|| TinError::Syntax {
					line: line_no,
					message: String::from("ASCII STL `vertex` requires 3 coordinates"),
				})?;
				let val = raw.parse::<f64>().map_err(|_| TinError::Syntax {
					line: line_no,
					message: format!("invalid ASCII STL coordinate `{raw}`"),
				})?;
				if !val.is_finite() {
					return Err(TinError::Syntax {
						line: line_no,
						message: format!("non-finite ASCII STL coordinate `{raw}`"),
					});
				}
				*slot = val;
			}
			current_verts.push(Vec3::new(coords[0], coords[1], coords[2]));
		} else if line.starts_with("endfacet") || line.starts_with("endloop") {
			if current_verts.len() == 3 {
				triangles.push(Triangle::new(current_verts[0], current_verts[1], current_verts[2]));
				current_verts.clear();
			} else if !current_verts.is_empty() && line.starts_with("endfacet") {
				return Err(TinError::Syntax {
					line: line_no,
					message: format!("ASCII STL facet had {} vertices instead of 3", current_verts.len()),
				});
			}
		}
	}

	Ok(TinMesh::new(triangles))
}
