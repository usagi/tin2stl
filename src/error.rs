//! Error definitions for `tin2stl`.

use std::{fmt, io};

/// Unified error type returned by TIN parsing, mesh transformation/extrusion, and STL reading/writing.
#[derive(Debug)]
pub enum TinError {
	/// Filesystem or stream I/O failure.
	Io(io::Error),
	/// Malformed TIN or ASCII STL input at a 1-based line number.
	Syntax {
		/// 1-based source line number (`0` when line context is not applicable, e.g. binary data).
		line: usize,
		/// Diagnostic description.
		message: String,
	},
	/// Invalid CLI argument or transformation option.
	InvalidOption(String),
	/// Input contained zero valid triangles.
	EmptyMesh,
	/// Solid base extrusion failed (e.g. non-positive thickness or zero non-vertical 2.5D triangles).
	InvalidExtrusion(String),
	/// Mesh exceeds the Binary STL `u32::MAX` facet limit.
	TooManyTriangles(usize),
}

impl fmt::Display for TinError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::Io(err) => write!(f, "I/O error: {err}"),
			Self::Syntax { line: 0, message } => write!(f, "parse error: {message}"),
			Self::Syntax { line, message } => write!(f, "parse error at line {line}: {message}"),
			Self::InvalidOption(msg) => write!(f, "invalid option: {msg}"),
			Self::EmptyMesh => f.write_str("mesh contains no valid triangles"),
			Self::InvalidExtrusion(msg) => write!(f, "cannot extrude solid base: {msg}"),
			Self::TooManyTriangles(count) => {
				write!(f, "triangle count ({count}) exceeds Binary STL u32::MAX limit")
			}
		}
	}
}

impl std::error::Error for TinError {
	fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
		match self {
			Self::Io(err) => Some(err),
			_ => None,
		}
	}
}

impl From<io::Error> for TinError {
	fn from(err: io::Error) -> Self {
		Self::Io(err)
	}
}
