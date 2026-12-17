//! Double-precision (`f64`) 3D triangle mesh geometry, GIS coordinate recentering, and watertight base extrusion.

use std::{collections::HashMap, ops::Sub};

use crate::error::TinError;

/// Double-precision 3D point or vector (`f64`), preserving full GIS / UTM / surveying coordinate precision
/// prior to `f32` STL emission.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
	/// X coordinate (Easting).
	pub x: f64,
	/// Y coordinate (Northing).
	pub y: f64,
	/// Z coordinate (Elevation).
	pub z: f64,
}

impl Vec3 {
	/// Constructs a new [`Vec3`].
	#[inline]
	#[must_use]
	pub const fn new(x: f64, y: f64, z: f64) -> Self {
		Self { x, y, z }
	}

	/// Returns `true` if all three coordinates are finite (`!NaN && !Infinite`).
	#[inline]
	#[must_use]
	pub const fn is_finite(self) -> bool {
		self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
	}

	/// 3D dot product (`self · rhs`).
	#[inline]
	#[must_use]
	pub fn dot(self, rhs: Self) -> f64 {
		self.x.mul_add(rhs.x, self.y.mul_add(rhs.y, self.z * rhs.z))
	}

	/// 3D cross product (`self × rhs`).
	#[inline]
	#[must_use]
	pub fn cross(self, rhs: Self) -> Self {
		Self {
			x: self.y.mul_add(rhs.z, -(self.z * rhs.y)),
			y: self.z.mul_add(rhs.x, -(self.x * rhs.z)),
			z: self.x.mul_add(rhs.y, -(self.y * rhs.x)),
		}
	}

	/// Euclidean norm (`|self|`).
	#[inline]
	#[must_use]
	pub fn length(self) -> f64 {
		self.dot(self).sqrt()
	}

	/// Unit vector in the direction of `self`, or `(0.0, 0.0, 0.0)` if degenerate (never produces `NaN`).
	#[inline]
	#[must_use]
	pub fn normalized_or_zero(self) -> Self {
		let len = self.length();
		if len.is_finite() && len > 1e-18 {
			Self {
				x: self.x / len,
				y: self.y / len,
				z: self.z / len,
			}
		} else {
			Self::new(0.0, 0.0, 0.0)
		}
	}

	/// Converts coordinates to IEEE-754 single precision `[f32; 3]` for STL output, canonicalizing `-0.0` to `0.0`.
	#[inline]
	#[must_use]
	#[allow(clippy::cast_possible_truncation)]
	pub fn to_f32_array(self) -> [f32; 3] {
		let clean = |v: f32| if v == 0.0 { 0.0 } else { v };
		[clean(self.x as f32), clean(self.y as f32), clean(self.z as f32)]
	}
}

impl Sub for Vec3 {
	type Output = Self;

	#[inline]
	fn sub(self, rhs: Self) -> Self::Output {
		Self {
			x: self.x - rhs.x,
			y: self.y - rhs.y,
			z: self.z - rhs.z,
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct VertexKey([u64; 3]);

impl VertexKey {
	#[inline]
	fn from_vec3(v: Vec3) -> Self {
		let canon = |c: f64| if c == 0.0 { 0.0_f64.to_bits() } else { c.to_bits() };
		Self([canon(v.x), canon(v.y), canon(v.z)])
	}
}

/// Single 3D triangle facet defined by three vertices `[v0, v1, v2]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Triangle {
	/// Ordered triangle vertices `[v0, v1, v2]` (right-hand rule determines outward normal).
	pub vertices: [Vec3; 3],
}

impl Triangle {
	/// Constructs a [`Triangle`] from three [`Vec3`] vertices.
	#[inline]
	#[must_use]
	pub const fn new(v0: Vec3, v1: Vec3, v2: Vec3) -> Self {
		Self { vertices: [v0, v1, v2] }
	}

	/// Unnormalized face normal `(v1 - v0) × (v2 - v0)` (magnitude equals twice the triangle area).
	#[inline]
	#[must_use]
	pub fn raw_normal(&self) -> Vec3 {
		let e1 = self.vertices[1] - self.vertices[0];
		let e2 = self.vertices[2] - self.vertices[0];
		e1.cross(e2)
	}

	/// Unit outward face normal, or `(0.0, 0.0, 0.0)` if the triangle is degenerate (never returns `NaN`).
	#[inline]
	#[must_use]
	pub fn normal(&self) -> Vec3 {
		self.raw_normal().normalized_or_zero()
	}

	/// Twice the 3D surface area of the triangle (`|(v1 - v0) × (v2 - v0)|`).
	#[inline]
	#[must_use]
	pub fn double_area(&self) -> f64 {
		self.raw_normal().length()
	}

	/// Signed 2D projected `(X, Y)` double-area (`> 0` for counter-clockwise `+Z` winding).
	#[inline]
	#[must_use]
	pub fn signed_xy_double_area(&self) -> f64 {
		let [v0, v1, v2] = self.vertices;
		(v1.x - v0.x).mul_add(v2.y - v0.y, -((v1.y - v0.y) * (v2.x - v0.x)))
	}

	/// Returns `true` if any coordinate is non-finite or the triangle's 3D area is below `eps`.
	#[inline]
	#[must_use]
	pub fn is_degenerate(&self, eps: f64) -> bool {
		!self.vertices.iter().all(|v| v.is_finite()) || self.double_area() <= eps
	}

	/// Returns a copy of this triangle with reversed vertex winding (`[v0, v2, v1]`), inverting its normal.
	#[inline]
	#[must_use]
	pub const fn flipped(self) -> Self {
		Self::new(self.vertices[0], self.vertices[2], self.vertices[1])
	}

	/// Returns a copy oriented so its Z normal component is non-negative (`normal.z >= 0.0`).
	#[inline]
	#[must_use]
	pub fn oriented_up(self) -> Self {
		if self.signed_xy_double_area() < 0.0 { self.flipped() } else { self }
	}
}

/// Axis-aligned 3D bounding box of a [`TinMesh`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundingBox {
	/// Minimum corner `(min_x, min_y, min_z)`.
	pub min: Vec3,
	/// Maximum corner `(max_x, max_y, max_z)`.
	pub max: Vec3,
}

impl BoundingBox {
	/// Center point `((min + max) / 2)`.
	#[inline]
	#[must_use]
	pub fn center(&self) -> Vec3 {
		Vec3::new(
			f64::midpoint(self.min.x, self.max.x),
			f64::midpoint(self.min.y, self.max.y),
			f64::midpoint(self.min.z, self.max.z),
		)
	}

	/// Span / dimensions `(max - min)`.
	#[inline]
	#[must_use]
	pub fn size(&self) -> Vec3 {
		self.max - self.min
	}
}

/// Coordinate transformation and solid-extrusion settings applied to a [`TinMesh`] in `f64` precision.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformOptions {
	/// Shift `(X, Y)` so the horizontal bounding-box midpoint sits at `(0.0, 0.0)`.
	/// Prevents `f32` precision loss on large GIS / UTM / Plane-Rectangular coordinates.
	pub center_xy: bool,
	/// Shift `Z` so `min_z` becomes `0.0` before scaling.
	pub zero_min_z: bool,
	/// Uniform `(X, Y, Z)` scale multiplier (default: `1.0`).
	pub scale: f64,
	/// Additional vertical `Z` exaggeration multiplier (default: `1.0`).
	pub z_scale: f64,
	/// Flip triangles with `normal.z < 0.0` so all terrain faces point upward (`+Z`).
	pub orient_up: bool,
	/// Filter out zero-area / collinear degenerate triangles (default: `true`).
	pub skip_degenerate: bool,
	/// If `Some(thickness)` (`> 0.0`), extrudes the 2.5D TIN surface into a watertight 3D-printable solid block
	/// with a flat base positioned `thickness` units below `min_z` (after scaling).
	pub extrude_base_thickness: Option<f64>,
}

impl Default for TransformOptions {
	fn default() -> Self {
		Self {
			center_xy: false,
			zero_min_z: false,
			scale: 1.0,
			z_scale: 1.0,
			orient_up: false,
			skip_degenerate: true,
			extrude_base_thickness: None,
		}
	}
}

/// Summary statistics produced by [`TinMesh::apply_transform`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformStats {
	/// Number of triangles before transformation.
	pub input_triangles: usize,
	/// Number of degenerate triangles skipped.
	pub skipped_degenerate: usize,
	/// Number of triangles in the resulting mesh (including any extruded walls and base).
	pub output_triangles: usize,
	/// Axis-aligned bounding box of the final transformed mesh.
	pub bounds: BoundingBox,
}

/// Collection of double-precision 3D triangles representing a TIN surface or closed solid mesh.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TinMesh {
	/// Triangle facets.
	pub triangles: Vec<Triangle>,
}

impl TinMesh {
	/// Wraps a vector of [`Triangle`]s into a [`TinMesh`].
	#[must_use]
	pub const fn new(triangles: Vec<Triangle>) -> Self {
		Self { triangles }
	}

	/// Number of triangles in the mesh.
	#[inline]
	#[must_use]
	pub fn len(&self) -> usize {
		self.triangles.len()
	}

	/// Returns `true` if the mesh has zero triangles.
	#[inline]
	#[must_use]
	pub fn is_empty(&self) -> bool {
		self.triangles.is_empty()
	}

	/// Computes the axis-aligned [`BoundingBox`] of all finite vertices in the mesh, or `None` if empty.
	#[must_use]
	pub fn bounding_box(&self) -> Option<BoundingBox> {
		let mut iter = self.triangles.iter().flat_map(|t| t.vertices.iter()).copied();
		let first = iter.next()?;
		let mut min = first;
		let mut max = first;
		for v in iter {
			min.x = min.x.min(v.x);
			min.y = min.y.min(v.y);
			min.z = min.z.min(v.z);
			max.x = max.x.max(v.x);
			max.y = max.y.max(v.y);
			max.z = max.z.max(v.z);
		}
		Some(BoundingBox { min, max })
	}

	/// Applies `options` (degenerate filtering, `f64` recentering, scaling, Z exaggeration, upward orientation,
	/// and optional watertight base extrusion) in place.
	///
	/// # Errors
	///
	/// Returns [`TinError::InvalidOption`], [`TinError::EmptyMesh`], or [`TinError::InvalidExtrusion`].
	pub fn apply_transform(&mut self, options: &TransformOptions) -> Result<TransformStats, TinError> {
		if !options.scale.is_finite() || options.scale <= 0.0 {
			return Err(TinError::InvalidOption(format!(
				"`scale` must be finite and > 0.0, got {}",
				options.scale
			)));
		}
		if !options.z_scale.is_finite() || options.z_scale <= 0.0 {
			return Err(TinError::InvalidOption(format!(
				"`z_scale` must be finite and > 0.0, got {}",
				options.z_scale
			)));
		}
		if let Some(thickness) = options.extrude_base_thickness
			&& (!thickness.is_finite() || thickness <= 0.0)
		{
			return Err(TinError::InvalidExtrusion(format!(
				"base thickness must be finite and > 0.0, got {thickness}"
			)));
		}

		let input_triangles = self.triangles.len();
		let mut skipped_degenerate = 0_usize;

		if options.skip_degenerate {
			self.triangles.retain(|tri| {
				if tri.is_degenerate(1e-18) {
					skipped_degenerate += 1;
					false
				} else {
					true
				}
			});
		}

		let pre_bounds = self.bounding_box().ok_or(TinError::EmptyMesh)?;
		let pre_center = pre_bounds.center();
		let dx = if options.center_xy { -pre_center.x } else { 0.0 };
		let dy = if options.center_xy { -pre_center.y } else { 0.0 };
		let dz = if options.zero_min_z { -pre_bounds.min.z } else { 0.0 };

		let xy_scale = options.scale;
		let total_z_scale = options.scale * options.z_scale;

		for tri in &mut self.triangles {
			for v in &mut tri.vertices {
				v.x = (v.x + dx) * xy_scale;
				v.y = (v.y + dy) * xy_scale;
				v.z = (v.z + dz) * total_z_scale;
			}
			if options.orient_up {
				*tri = tri.oriented_up();
			}
		}

		if let Some(thickness) = options.extrude_base_thickness {
			self.extrude_solid_base(thickness)?;
		}

		let bounds = self.bounding_box().ok_or(TinError::EmptyMesh)?;
		Ok(TransformStats {
			input_triangles,
			skipped_degenerate,
			output_triangles: self.triangles.len(),
			bounds,
		})
	}

	/// Extrudes a 2.5D TIN surface downward by `thickness` below its current `min_z`, constructing
	/// vertical perimeter/hole walls and a matching flat base so the mesh becomes a closed, outward-oriented
	/// 2-manifold solid ready for 3D printing.
	///
	/// # Errors
	///
	/// Returns [`TinError::InvalidExtrusion`] if `thickness <= 0.0`, no non-vertical 2.5D triangles exist,
	/// or the TIN contains no exterior boundary edges (e.g. already a closed 3D solid).
	pub fn extrude_solid_base(&mut self, thickness: f64) -> Result<(), TinError> {
		if !thickness.is_finite() || thickness <= 0.0 {
			return Err(TinError::InvalidExtrusion(format!(
				"base thickness must be finite and > 0.0, got {thickness}"
			)));
		}

		let top_triangles: Vec<Triangle> = self
			.triangles
			.iter()
			.copied()
			.filter(|t| t.signed_xy_double_area().abs() > 1e-15)
			.map(Triangle::oriented_up)
			.collect();

		if top_triangles.is_empty() {
			return Err(TinError::InvalidExtrusion(String::from(
				"no non-vertical 2.5D surface triangles available for base extrusion",
			)));
		}

		let min_z = top_triangles
			.iter()
			.flat_map(|t| t.vertices.iter())
			.map(|v| v.z)
			.fold(f64::INFINITY, f64::min);
		let base_z = min_z - thickness;

		// Count directed half-edges `(u -> v)` across the upward-oriented top surface.
		// Interior edges appear once as `(u -> v)` and once as `(v -> u)` and cancel out.
		let mut edge_balance: HashMap<(VertexKey, VertexKey), (i32, Vec3, Vec3)> = HashMap::with_capacity(top_triangles.len() * 3);

		for tri in &top_triangles {
			let [v0, v1, v2] = tri.vertices;
			for (u, v) in [(v0, v1), (v1, v2), (v2, v0)] {
				let ku = VertexKey::from_vec3(u);
				let kv = VertexKey::from_vec3(v);
				if ku == kv {
					continue;
				}
				if let Some((count, _, _)) = edge_balance.get_mut(&(kv, ku))
					&& *count > 0
				{
					*count -= 1;
					continue;
				}
				edge_balance
					.entry((ku, kv))
					.and_modify(|(count, _, _)| *count += 1)
					.or_insert((1, u, v));
			}
		}

		let mut boundary_edges: Vec<(Vec3, Vec3)> = Vec::new();
		for &(count, u, v) in edge_balance.values() {
			for _ in 0..count {
				boundary_edges.push((u, v));
			}
		}

		if boundary_edges.is_empty() {
			return Err(TinError::InvalidExtrusion(String::from(
				"surface has no open boundary edges (input may already be a closed 3D mesh)",
			)));
		}

		// Sort boundary edges deterministically so output triangle order is 100% reproducible across runs.
		boundary_edges.sort_by(|(ua, va), (ub, vb)| {
			(ua.x, ua.y, ua.z, va.x, va.y, va.z)
				.partial_cmp(&(ub.x, ub.y, ub.z, vb.x, vb.y, vb.z))
				.unwrap_or(std::cmp::Ordering::Equal)
		});

		let mut solid = Vec::with_capacity(top_triangles.len() * 2 + boundary_edges.len() * 2);

		// 1. Upward-oriented top terrain triangles (+Z)
		solid.extend_from_slice(&top_triangles);

		// 2. Outward-oriented vertical side walls connecting top `(u -> v)` to base `(bu -> bv)`
		for (u, v) in boundary_edges {
			let bu = Vec3::new(u.x, u.y, base_z);
			let bv = Vec3::new(v.x, v.y, base_z);
			solid.push(Triangle::new(u, bu, bv));
			solid.push(Triangle::new(u, bv, v));
		}

		// 3. Downward-oriented flat bottom triangles (`-Z`, exact reversed projection of top triangulation)
		for tri in &top_triangles {
			let [v0, v1, v2] = tri.vertices;
			let b0 = Vec3::new(v0.x, v0.y, base_z);
			let b1 = Vec3::new(v1.x, v1.y, base_z);
			let b2 = Vec3::new(v2.x, v2.y, base_z);
			solid.push(Triangle::new(b0, b2, b1));
		}

		self.triangles = solid;
		Ok(())
	}

	/// Computes the signed volume of a closed triangle mesh (`1/6 * sum(v0 · (v1 × v2))`).
	///
	/// For an outward-oriented watertight solid, this value is strictly positive and equals its enclosed 3D volume.
	#[must_use]
	pub fn signed_volume(&self) -> f64 {
		let mut sum6 = 0.0_f64;
		for tri in &self.triangles {
			let [v0, v1, v2] = tri.vertices;
			sum6 += v0.dot(v1.cross(v2));
		}
		sum6 / 6.0
	}

	/// Checks whether the mesh is a closed, edge-matched 2-manifold solid:
	/// every directed half-edge `(A -> B)` occurs the exact same number of times (`>= 1`) as its reverse `(B -> A)`,
	/// with zero unmatched boundary edges and zero degenerate duplicate-vertex edges.
	#[must_use]
	pub fn is_watertight_manifold(&self) -> bool {
		if self.triangles.is_empty() {
			return false;
		}
		let mut directed_counts: HashMap<(VertexKey, VertexKey), usize> = HashMap::with_capacity(self.triangles.len() * 3);
		for tri in &self.triangles {
			let [v0, v1, v2] = tri.vertices;
			for (u, v) in [(v0, v1), (v1, v2), (v2, v0)] {
				let ku = VertexKey::from_vec3(u);
				let kv = VertexKey::from_vec3(v);
				if ku == kv {
					return false;
				}
				*directed_counts.entry((ku, kv)).or_insert(0) += 1;
			}
		}

		for (&(ku, kv), &fwd_count) in &directed_counts {
			if fwd_count != 1 {
				return false;
			}
			if directed_counts.get(&(kv, ku)).copied() != Some(1) {
				return false;
			}
		}
		true
	}
}
