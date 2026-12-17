use std::process::Command;

use tin2stl::{StlFormat, TinError, TinFormat, TransformOptions, detect_tin_format, encode_stl, parse_stl_bytes, parse_tin_str};

#[test]
fn nine_column_flexible_separators_comments_degenerate_handling_and_valid_ascii_stl() {
	let src = "\u{feff}\
# Comment line 1
// Comment line 2
; Comment line 3

0.0, 0.0, 1.0,   1.0, 0.0, 1.0,   0.0, 1.0, 1.0
1.0\t0.0\t1.0\t\t0.0  1.0  1.0   1.0 1.0 1.0
# Collinear degenerate triangle (all points on y = x):
0.0 0.0 0.0   1.0 1.0 1.0   2.0 2.0 2.0
";

	assert_eq!(detect_tin_format(src).unwrap(), TinFormat::NineColumn);
	let mut mesh = parse_tin_str(src).unwrap();
	assert_eq!(mesh.len(), 3);

	// Even before filtering, the degenerate triangle's normal must NEVER contain NaN!
	let degen_norm = mesh.triangles[2].normal();
	assert!(degen_norm.is_finite());
	assert_eq!(degen_norm.to_f32_array(), [0.0, 0.0, 0.0]);

	// Default transform filters out the 1 degenerate triangle
	let stats = mesh.apply_transform(&TransformOptions::default()).unwrap();
	assert_eq!(stats.input_triangles, 3);
	assert_eq!(stats.skipped_degenerate, 1);
	assert_eq!(stats.output_triangles, 2);

	// ASCII STL must start with `solid` and end with `endsolid` (fixing v1.0 missing `endsolid`)
	let ascii_bytes = encode_stl(&mesh, StlFormat::Ascii, "terrain patch").unwrap();
	let ascii_str = std::str::from_utf8(&ascii_bytes).unwrap();
	assert!(ascii_str.starts_with("solid terrain_patch\n"));
	assert!(ascii_str.ends_with("endsolid terrain_patch\n"));
	assert!(!ascii_str.contains("NaN"));

	// Both ASCII and Binary STL round-trip cleanly via `parse_stl_bytes`
	let from_ascii = parse_stl_bytes(&ascii_bytes).unwrap();
	assert_eq!(from_ascii.len(), 2);

	let bin_bytes = encode_stl(&mesh, StlFormat::Binary, "terrain_patch").unwrap();
	assert_eq!(bin_bytes.len(), 84 + 2 * 50);
	let from_bin = parse_stl_bytes(&bin_bytes).unwrap();
	assert_eq!(from_bin, from_ascii);
}

#[test]
fn auto_detects_aquaveo_tin_off_and_obj_formats() {
	let aquaveo = "\
TIN
BEGT
TNAM mount_yotei_sample
VERT 4
0.0 0.0 10.0 0
10.0 0.0 12.0 0
10.0 10.0 15.0 0
0.0 10.0 11.0 0
TRI 2
1 2 3
1 3 4
ENDT
";
	assert_eq!(detect_tin_format(aquaveo).unwrap(), TinFormat::Aquaveo);
	let aq_mesh = parse_tin_str(aquaveo).unwrap();
	assert_eq!(aq_mesh.len(), 2);

	let off = "\
OFF
4 1 0
0 0 0
2 0 0
2 2 0
0 2 0
4 0 1 2 3
";
	assert_eq!(detect_tin_format(off).unwrap(), TinFormat::Off);
	let off_mesh = parse_tin_str(off).unwrap();
	assert_eq!(off_mesh.len(), 2, "OFF quad face should be fan-triangulated into 2 triangles");

	let obj = "\
# Wavefront OBJ quad with v/vt/vn slashes and negative indices
v 0.0 0.0 5.0
v 4.0 0.0 5.0
v 4.0 3.0 5.0
v 0.0 3.0 5.0
f 1/1/1 2/2/1 3/3/1 4/4/1
f -4 -3 -2
";
	assert_eq!(detect_tin_format(obj).unwrap(), TinFormat::Obj);
	let obj_mesh = parse_tin_str(obj).unwrap();
	assert_eq!(obj_mesh.len(), 3);

	// Syntax error line-number reporting
	let bad = "0 0 0  1 0 0\n";
	match parse_tin_str(bad) {
		Err(TinError::Syntax { line: 1, .. }) => {}
		other => panic!("expected line 1 syntax error, got {other:?}"),
	}
}

#[test]
fn f64_gis_coordinate_recentering_prevents_f32_utm_quantization_jitter() {
	// Large UTM-like coordinate (~3,850,123m) with a 0.10m triangle width.
	// In raw `f32`, ULP at 3.85e6 is 0.25m, distorting 0.10m details severely!
	let tin = "3850123.35 4120987.10 125.0  3850123.45 4120987.10 125.0  3850123.35 4120987.20 125.5\n";
	let mut mesh = parse_tin_str(tin).unwrap();
	mesh.apply_transform(&TransformOptions {
		center_xy: true,
		zero_min_z: true,
		..TransformOptions::default()
	})
	.unwrap();

	let bin = encode_stl(&mesh, StlFormat::Binary, "utm").unwrap();
	let decoded = parse_stl_bytes(&bin).unwrap();
	let span = decoded.bounding_box().unwrap().size();

	assert!((span.x - 0.10).abs() < 1e-6, "expected exact 0.10m X span, got {}", span.x);
	assert!((span.y - 0.10).abs() < 1e-6, "expected exact 0.10m Y span, got {}", span.y);
	assert!((span.z - 0.50).abs() < 1e-6, "expected exact 0.50m Z span, got {}", span.z);
}

#[test]
fn watertight_manifold_extrusion_handles_mixed_winding_and_interior_holes_with_exact_volume() {
	// Build a 3x3 grid of 1x1 squares at Z = 10.0, omitting the center square (1..2, 1..2) to create an interior hole!
	// Total top area = 9 - 1 = 8.0. Extruding by thickness = 3.0 must produce a closed genus-1 torus-like solid
	// with exact enclosed volume = 8.0 * 3.0 = 24.0 and 0 open edges!
	let mut lines = Vec::new();
	let mut flip_toggle = false;
	for gx in 0..3 {
		for gy in 0..3 {
			if gx == 1 && gy == 1 {
				continue; // central courtyard hole!
			}
			let x0 = f64::from(gx);
			let y0 = f64::from(gy);
			let x1 = x0 + 1.0;
			let y1 = y0 + 1.0;
			let z = 10.0;

			// Intentionally alternate CW and CCW winding to test automatic upward orientation during extrusion!
			if flip_toggle {
				lines.push(format!("{x0} {y0} {z}  {x0} {y1} {z}  {x1} {y0} {z}"));
			} else {
				lines.push(format!("{x0} {y0} {z}  {x1} {y0} {z}  {x0} {y1} {z}"));
			}
			lines.push(format!("{x1} {y0} {z}  {x1} {y1} {z}  {x0} {y1} {z}"));
			flip_toggle = !flip_toggle;
		}
	}

	let mut mesh = parse_tin_str(&lines.join("\n")).unwrap();
	assert!(!mesh.is_watertight_manifold(), "raw 2.5D surface sheet is open before extrusion");

	let stats = mesh
		.apply_transform(&TransformOptions {
			extrude_base_thickness: Some(3.0),
			..TransformOptions::default()
		})
		.unwrap();

	// 8 squares = 16 top + 16 bottom = 32 triangles; outer perimeter = 12 edges (24 tris) + inner hole = 4 edges (8 tris) -> 64 total!
	assert_eq!(stats.output_triangles, 64);
	assert!(
		mesh.is_watertight_manifold(),
		"extruded terrain with hole must be 100% watertight 2-manifold"
	);
	assert!(
		(mesh.signed_volume() - 24.0).abs() < 1e-9,
		"expected analytical volume 24.0, got {}",
		mesh.signed_volume()
	);
}

#[test]
fn cli_multi_file_drag_and_drop_and_extrude_flags_work_end_to_end() {
	let exe = env!("CARGO_BIN_EXE_tin2stl");
	let tmp_dir = std::env::temp_dir().join(format!("tin2stl_cli_test_{}", std::process::id()));
	std::fs::create_dir_all(&tmp_dir).unwrap();

	let f1 = tmp_dir.join("tile_a.tin");
	let f2 = tmp_dir.join("tile_b.tin");
	std::fs::write(&f1, "0 0 1  2 0 1  0 2 2\n2 0 1  2 2 3  0 2 2\n").unwrap();
	std::fs::write(&f2, "0 0 5  1 0 5  0 1 5\n").unwrap();

	// Simulate Windows Explorer multi-file drag-and-drop with `--extrude-base 1.5 -q`
	let status = Command::new(exe)
		.arg("--extrude-base")
		.arg("1.5")
		.arg("-q")
		.arg(&f1)
		.arg(&f2)
		.status()
		.unwrap();
	assert!(status.success());

	let stl1 = std::fs::read(tmp_dir.join("tile_a.tin.stl")).unwrap();
	let stl2 = std::fs::read(tmp_dir.join("tile_b.tin.stl")).unwrap();
	let m1 = parse_stl_bytes(&stl1).unwrap();
	let m2 = parse_stl_bytes(&stl2).unwrap();
	assert!(m1.is_watertight_manifold());
	assert!(m2.is_watertight_manifold());

	let _ = std::fs::remove_dir_all(&tmp_dir);
}
