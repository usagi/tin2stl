//! Auto-detecting TIN & surface mesh parsers:
//! 1. **9-Column Triangle TIN** (`x1 y1 z1 x2 y2 z2 x3 y3 z3`, whitespace or comma separated)
//! 2. **AQUAVEO ASCII `.tin`** (`TIN` / `BEGT` / `VERT` / `TRI` / `ENDT`)
//! 3. **Geomview `OFF`** (`OFF` header + vertex/face tables)
//! 4. **Wavefront `OBJ`** (`v x y z` + `f i j k ...`)

use std::{cmp::Ordering, io::BufRead};

use crate::{
	error::TinError,
	mesh::{TinMesh, Triangle, Vec3},
};

/// Detected TIN / triangulated surface text format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TinFormat {
	/// One triangle per line (`x1 y1 z1 x2 y2 z2 x3 y3 z3`), whitespace or comma separated.
	NineColumn,
	/// Civil-engineering / hydrology AQUAVEO ASCII `.tin` (`TIN` / `BEGT` / `VERT` / `TRI` / `ENDT`).
	Aquaveo,
	/// Geomview Object File Format (`OFF`).
	Off,
	/// Wavefront `.obj` (`v` + `f`).
	Obj,
}

/// Auto-detects the input format of `source` and parses it into a double-precision [`TinMesh`].
///
/// Strips UTF-8 BOM if present, skips blank lines, and supports `#`, `//`, and `;` comments.
///
/// # Errors
///
/// Returns [`TinError::Syntax`] with a 1-based line number on malformed coordinates or indices,
/// or [`TinError::EmptyMesh`] if no triangles are present.
pub fn parse_tin_str(source: &str) -> Result<TinMesh, TinError> {
	let clean = source.strip_prefix('\u{feff}').unwrap_or(source);
	let format = detect_tin_format(clean)?;
	let mesh = match format {
		TinFormat::NineColumn => parse_nine_column(clean)?,
		TinFormat::Aquaveo => parse_aquaveo(clean)?,
		TinFormat::Off => parse_off(clean)?,
		TinFormat::Obj => parse_obj(clean)?,
	};
	if mesh.is_empty() {
		return Err(TinError::EmptyMesh);
	}
	Ok(mesh)
}

/// Reads UTF-8 text from `reader` and parses it via [`parse_tin_str`].
///
/// # Errors
///
/// Returns [`TinError::Io`], [`TinError::Syntax`], or [`TinError::EmptyMesh`].
pub fn parse_tin_reader<R: BufRead>(mut reader: R) -> Result<TinMesh, TinError> {
	let mut buf = String::new();
	reader.read_to_string(&mut buf)?;
	parse_tin_str(&buf)
}

/// Auto-detects [`TinFormat`] from the first meaningful line of `source`.
///
/// # Errors
///
/// Returns [`TinError::EmptyMesh`] if `source` contains only whitespace or comments.
pub fn detect_tin_format(source: &str) -> Result<TinFormat, TinError> {
	let clean = source.strip_prefix('\u{feff}').unwrap_or(source);
	for raw_line in clean.lines() {
		let line = strip_comment(raw_line).trim();
		if line.is_empty() {
			continue;
		}
		let first_tok = split_tokens(line).next().unwrap_or_default();
		if first_tok.eq_ignore_ascii_case("TIN") || first_tok.eq_ignore_ascii_case("BEGT") || first_tok.eq_ignore_ascii_case("VERT") {
			return Ok(TinFormat::Aquaveo);
		}
		if first_tok == "OFF" || first_tok == "COFF" {
			return Ok(TinFormat::Off);
		}
		if matches!(first_tok, "v" | "vn" | "vt" | "f" | "o" | "g" | "mtllib" | "usemtl") {
			return Ok(TinFormat::Obj);
		}
		return Ok(TinFormat::NineColumn);
	}
	Err(TinError::EmptyMesh)
}

#[inline]
fn strip_comment(line: &str) -> &str {
	let mut s = line;
	if let Some((head, _)) = s.split_once('#') {
		s = head;
	}
	if let Some((head, _)) = s.split_once("//") {
		s = head;
	}
	if let Some((head, _)) = s.split_once(';') {
		s = head;
	}
	s
}

#[inline]
fn split_tokens(line: &str) -> impl Iterator<Item = &str> {
	line.split(|c: char| c.is_ascii_whitespace() || c == ',').filter(|s| !s.is_empty())
}

fn parse_f64_tok(tok: &str, line_no: usize) -> Result<f64, TinError> {
	let val = tok.parse::<f64>().map_err(|_| TinError::Syntax {
		line: line_no,
		message: format!("expected floating-point coordinate, found `{tok}`"),
	})?;
	if !val.is_finite() {
		return Err(TinError::Syntax {
			line: line_no,
			message: format!("non-finite coordinate `{tok}` is not allowed"),
		});
	}
	Ok(val)
}

fn parse_xyz_tokens<'a>(mut toks: impl Iterator<Item = &'a str>, line_no: usize) -> Result<Vec3, TinError> {
	let x = parse_f64_tok(
		toks.next().ok_or_else(|| TinError::Syntax {
			line: line_no,
			message: String::from("missing vertex X coordinate"),
		})?,
		line_no,
	)?;
	let y = parse_f64_tok(
		toks.next().ok_or_else(|| TinError::Syntax {
			line: line_no,
			message: String::from("missing vertex Y coordinate"),
		})?,
		line_no,
	)?;
	let z = parse_f64_tok(
		toks.next().ok_or_else(|| TinError::Syntax {
			line: line_no,
			message: String::from("missing vertex Z coordinate"),
		})?,
		line_no,
	)?;
	Ok(Vec3::new(x, y, z))
}

fn parse_usize_tok(tok: &str, label: &str, line_no: usize) -> Result<usize, TinError> {
	tok.parse::<usize>().map_err(|_| TinError::Syntax {
		line: line_no,
		message: format!("invalid {label} `{tok}`"),
	})
}

fn parse_nine_column(source: &str) -> Result<TinMesh, TinError> {
	let mut triangles = Vec::new();
	for (idx, raw_line) in source.lines().enumerate() {
		let line_no = idx + 1;
		let line = strip_comment(raw_line).trim();
		if line.is_empty() {
			continue;
		}
		let mut coords = [0.0_f64; 9];
		let mut count = 0_usize;
		for tok in split_tokens(line) {
			if count < 9 {
				coords[count] = parse_f64_tok(tok, line_no)?;
			}
			count += 1;
		}
		if count != 9 {
			return Err(TinError::Syntax {
				line: line_no,
				message: format!("expected 9 coordinates (`x1 y1 z1 x2 y2 z2 x3 y3 z3`), found {count}"),
			});
		}
		triangles.push(Triangle::new(
			Vec3::new(coords[0], coords[1], coords[2]),
			Vec3::new(coords[3], coords[4], coords[5]),
			Vec3::new(coords[6], coords[7], coords[8]),
		));
	}
	Ok(TinMesh::new(triangles))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AquaveoState {
	Idle,
	ReadingVerts(usize),
	ReadingTris(usize),
}

fn parse_aquaveo_tri_row(line: &str, vertices: &[Vec3], line_no: usize) -> Result<Triangle, TinError> {
	let mut toks = split_tokens(line);
	let mut tri_idx = [0_usize; 3];
	for slot in &mut tri_idx {
		let raw = toks.next().ok_or_else(|| TinError::Syntax {
			line: line_no,
			message: String::from("AQUAVEO TRI row requires 3 1-based vertex indices"),
		})?;
		let one_based = parse_usize_tok(raw, "vertex index", line_no)?;
		if one_based == 0 || one_based > vertices.len() {
			return Err(TinError::Syntax {
				line: line_no,
				message: format!("AQUAVEO 1-based vertex index {one_based} out of bounds (1..={})", vertices.len()),
			});
		}
		*slot = one_based - 1;
	}
	Ok(Triangle::new(vertices[tri_idx[0]], vertices[tri_idx[1]], vertices[tri_idx[2]]))
}

fn parse_aquaveo(source: &str) -> Result<TinMesh, TinError> {
	let mut vertices: Vec<Vec3> = Vec::new();
	let mut triangles: Vec<Triangle> = Vec::new();
	let mut state = AquaveoState::Idle;

	for (idx, raw_line) in source.lines().enumerate() {
		let line_no = idx + 1;
		let line = strip_comment(raw_line).trim();
		if line.is_empty() {
			continue;
		}

		match state {
			AquaveoState::ReadingVerts(remaining) if remaining > 0 => {
				vertices.push(parse_xyz_tokens(split_tokens(line), line_no)?);
				state = if remaining == 1 {
					AquaveoState::Idle
				} else {
					AquaveoState::ReadingVerts(remaining - 1)
				};
				continue;
			}
			AquaveoState::ReadingTris(remaining) if remaining > 0 => {
				triangles.push(parse_aquaveo_tri_row(line, &vertices, line_no)?);
				state = if remaining == 1 {
					AquaveoState::Idle
				} else {
					AquaveoState::ReadingTris(remaining - 1)
				};
				continue;
			}
			_ => {}
		}

		let mut toks = split_tokens(line);
		let Some(cmd) = toks.next() else {
			continue;
		};
		if cmd.eq_ignore_ascii_case("VERT") {
			let count_str = toks.next().ok_or_else(|| TinError::Syntax {
				line: line_no,
				message: String::from("`VERT` requires a vertex count"),
			})?;
			let count = parse_usize_tok(count_str, "`VERT` count", line_no)?;
			vertices.clear();
			vertices.reserve(count);
			state = if count == 0 {
				AquaveoState::Idle
			} else {
				AquaveoState::ReadingVerts(count)
			};
		} else if cmd.eq_ignore_ascii_case("TRI") {
			let count_str = toks.next().ok_or_else(|| TinError::Syntax {
				line: line_no,
				message: String::from("`TRI` requires a triangle count"),
			})?;
			let count = parse_usize_tok(count_str, "`TRI` count", line_no)?;
			triangles.reserve(count);
			state = if count == 0 {
				AquaveoState::Idle
			} else {
				AquaveoState::ReadingTris(count)
			};
		} else if cmd.eq_ignore_ascii_case("BEGT") {
			vertices.clear();
		}
	}

	match state {
		AquaveoState::ReadingVerts(rem) => Err(TinError::Syntax {
			line: source.lines().count(),
			message: format!("unexpected EOF while reading AQUAVEO `VERT` block ({rem} vertices remaining)"),
		}),
		AquaveoState::ReadingTris(rem) => Err(TinError::Syntax {
			line: source.lines().count(),
			message: format!("unexpected EOF while reading AQUAVEO `TRI` block ({rem} triangles remaining)"),
		}),
		AquaveoState::Idle => Ok(TinMesh::new(triangles)),
	}
}

fn parse_off_counts<'a>(
	mut hdr_toks: impl Iterator<Item = &'a str>,
	hdr_line_no: usize,
	non_empty_lines: &mut impl Iterator<Item = (usize, &'a str)>,
) -> Result<(usize, usize, usize), TinError> {
	if let Some(vert_tok) = hdr_toks.next() {
		let face_tok = hdr_toks.next().ok_or_else(|| TinError::Syntax {
			line: hdr_line_no,
			message: String::from("OFF header missing face count"),
		})?;
		let verts = parse_usize_tok(vert_tok, "OFF vertex count", hdr_line_no)?;
		let faces = parse_usize_tok(face_tok, "OFF face count", hdr_line_no)?;
		Ok((hdr_line_no, verts, faces))
	} else {
		let (ln, counts_line) = non_empty_lines.next().ok_or(TinError::Syntax {
			line: hdr_line_no,
			message: String::from("missing OFF counts line (`num_vertices num_faces num_edges`)"),
		})?;
		let mut ctoks = split_tokens(counts_line);
		let vert_tok = ctoks.next().ok_or_else(|| TinError::Syntax {
			line: ln,
			message: String::from("missing OFF vertex count"),
		})?;
		let face_tok = ctoks.next().ok_or_else(|| TinError::Syntax {
			line: ln,
			message: String::from("missing OFF face count"),
		})?;
		let verts = parse_usize_tok(vert_tok, "OFF vertex count", ln)?;
		let faces = parse_usize_tok(face_tok, "OFF face count", ln)?;
		Ok((ln, verts, faces))
	}
}

fn parse_off(source: &str) -> Result<TinMesh, TinError> {
	let mut non_empty_lines = source
		.lines()
		.enumerate()
		.map(|(i, l)| (i + 1, strip_comment(l).trim()))
		.filter(|(_, l)| !l.is_empty());

	let Some((hdr_line_no, hdr)) = non_empty_lines.next() else {
		return Err(TinError::EmptyMesh);
	};

	let mut hdr_toks = split_tokens(hdr);
	let magic = hdr_toks.next().unwrap_or_default();
	if magic != "OFF" && magic != "COFF" {
		return Err(TinError::Syntax {
			line: hdr_line_no,
			message: format!("expected `OFF` header, found `{magic}`"),
		});
	}

	let (counts_line_no, n_verts, n_faces) = parse_off_counts(hdr_toks, hdr_line_no, &mut non_empty_lines)?;

	let mut vertices = Vec::with_capacity(n_verts);
	for _ in 0..n_verts {
		let (ln, vline) = non_empty_lines.next().ok_or(TinError::Syntax {
			line: counts_line_no,
			message: String::from("unexpected EOF in OFF vertex list"),
		})?;
		vertices.push(parse_xyz_tokens(split_tokens(vline), ln)?);
	}

	let mut triangles = Vec::with_capacity(n_faces);
	for _ in 0..n_faces {
		let (ln, fline) = non_empty_lines.next().ok_or(TinError::Syntax {
			line: counts_line_no,
			message: String::from("unexpected EOF in OFF face list"),
		})?;
		let mut ftoks = split_tokens(fline);
		let arity_str = ftoks.next().ok_or_else(|| TinError::Syntax {
			line: ln,
			message: String::from("missing OFF face vertex count"),
		})?;
		let arity = parse_usize_tok(arity_str, "OFF face vertex count", ln)?;
		if arity < 3 {
			return Err(TinError::Syntax {
				line: ln,
				message: format!("OFF face must have at least 3 vertices, got {arity}"),
			});
		}
		let mut face_verts = Vec::with_capacity(arity);
		for _ in 0..arity {
			let idx_str = ftoks.next().ok_or_else(|| TinError::Syntax {
				line: ln,
				message: String::from("OFF face has fewer vertex indices than declared"),
			})?;
			let vi = parse_usize_tok(idx_str, "OFF vertex index", ln)?;
			if vi >= vertices.len() {
				return Err(TinError::Syntax {
					line: ln,
					message: format!("OFF vertex index {vi} out of bounds (0..{})", vertices.len()),
				});
			}
			face_verts.push(vertices[vi]);
		}
		for i in 1..(arity - 1) {
			triangles.push(Triangle::new(face_verts[0], face_verts[i], face_verts[i + 1]));
		}
	}

	Ok(TinMesh::new(triangles))
}

fn parse_obj(source: &str) -> Result<TinMesh, TinError> {
	let mut vertices: Vec<Vec3> = Vec::new();
	let mut triangles: Vec<Triangle> = Vec::new();

	for (idx, raw_line) in source.lines().enumerate() {
		let line_no = idx + 1;
		let line = strip_comment(raw_line).trim();
		if line.is_empty() {
			continue;
		}
		let mut toks = line.split_ascii_whitespace();
		let Some(tag) = toks.next() else {
			continue;
		};
		if tag == "v" {
			vertices.push(parse_xyz_tokens(toks, line_no)?);
		} else if tag == "f" {
			let mut face_verts = Vec::new();
			for vspec in toks {
				let v_idx_str = vspec.split('/').next().unwrap_or(vspec);
				let raw_idx = v_idx_str.parse::<isize>().map_err(|_| TinError::Syntax {
					line: line_no,
					message: format!("invalid OBJ face vertex index `{vspec}`"),
				})?;
				let resolved = match raw_idx.cmp(&0) {
					Ordering::Greater => {
						let one_based = raw_idx.cast_unsigned();
						if one_based > vertices.len() {
							return Err(TinError::Syntax {
								line: line_no,
								message: format!("OBJ vertex index {one_based} out of bounds (1..={})", vertices.len()),
							});
						}
						one_based - 1
					}
					Ordering::Less => {
						let rel = (-raw_idx).cast_unsigned();
						if rel > vertices.len() {
							return Err(TinError::Syntax {
								line: line_no,
								message: format!("OBJ relative vertex index {raw_idx} out of bounds"),
							});
						}
						vertices.len() - rel
					}
					Ordering::Equal => {
						return Err(TinError::Syntax {
							line: line_no,
							message: String::from("OBJ vertex indices are 1-based (`0` is invalid)"),
						});
					}
				};
				face_verts.push(vertices[resolved]);
			}
			if face_verts.len() < 3 {
				return Err(TinError::Syntax {
					line: line_no,
					message: String::from("OBJ `f` face requires at least 3 vertices"),
				});
			}
			for i in 1..(face_verts.len() - 1) {
				triangles.push(Triangle::new(face_verts[0], face_verts[i], face_verts[i + 1]));
			}
		}
	}

	Ok(TinMesh::new(triangles))
}
