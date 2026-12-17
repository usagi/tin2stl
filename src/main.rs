//! Zero-dependency `tin2stl` CLI (supports multi-file Windows drag-and-drop as well as Unix `stdin`/`stdout` pipes).

use std::{
	env,
	fs::File,
	io::{self, BufReader},
	path::{Path, PathBuf},
	process::ExitCode,
};

use tin2stl::{StlFormat, TinError, TransformOptions, parse_tin_reader, write_stl};

const HELP_TEXT: &str = "\
tin2stl 2.0.0 — Convert TIN (Triangulated Irregular Network) meshes to Binary or ASCII STL

USAGE:
    tin2stl [OPTIONS] <INPUT.tin>...
    tin2stl [OPTIONS] - [-o <OUTPUT.stl>]

    (Tip: On Windows, you can drag-and-drop one or more `.tin` files directly onto `tin2stl.exe`
     to generate `<file>.tin.stl` next to each source file.)

INPUT FORMATS (auto-detected):
    - 9-column triangle lines (`x1 y1 z1 x2 y2 z2 x3 y3 z3`, whitespace or comma separated)
    - AQUAVEO ASCII `.tin` (`TIN` / `BEGT` / `VERT` / `TRI` / `ENDT`)
    - Geomview `OFF` (`OFF` header + vertex/face tables)
    - Wavefront `OBJ` (`v` + `f` subset)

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
";

#[derive(Debug, Default)]
struct CliConfig {
	inputs: Vec<String>,
	out: Option<String>,
	format: StlFormat,
	solid_name: Option<String>,
	transform: TransformOptions,
	quiet: bool,
	show_help: bool,
	show_version: bool,
}

fn parse_cli_args<I>(args: I) -> Result<CliConfig, TinError>
where
	I: IntoIterator<Item = String>,
{
	let mut cfg = CliConfig {
		transform: TransformOptions::default(),
		..CliConfig::default()
	};
	let mut iter = args.into_iter();
	let mut positional_only = false;

	while let Some(arg) = iter.next() {
		if positional_only {
			cfg.inputs.push(arg);
			continue;
		}
		match arg.as_str() {
			"--" => positional_only = true,
			"-h" | "--help" => cfg.show_help = true,
			"-V" | "--version" => cfg.show_version = true,
			"-b" | "--binary" => cfg.format = StlFormat::Binary,
			"-a" | "--ascii" => cfg.format = StlFormat::Ascii,
			"-c" | "--center" | "--center-xy" => cfg.transform.center_xy = true,
			"--zero-z" => cfg.transform.zero_min_z = true,
			"--orient-up" => cfg.transform.orient_up = true,
			"--keep-degenerate" => cfg.transform.skip_degenerate = false,
			"-q" | "--quiet" => cfg.quiet = true,
			"-o" | "--out" => {
				let val = iter
					.next()
					.ok_or_else(|| TinError::InvalidOption(String::from("`-o` / `--out` requires a file path")))?;
				cfg.out = Some(val);
			}
			"-n" | "--name" => {
				let val = iter
					.next()
					.ok_or_else(|| TinError::InvalidOption(String::from("`-n` / `--name` requires a solid name")))?;
				cfg.solid_name = Some(val);
			}
			"-s" | "--scale" => {
				let raw = iter
					.next()
					.ok_or_else(|| TinError::InvalidOption(String::from("`-s` / `--scale` requires a number")))?;
				cfg.transform.scale = raw
					.parse::<f64>()
					.map_err(|_| TinError::InvalidOption(format!("invalid `--scale` value `{raw}`")))?;
			}
			"-z" | "--z-scale" => {
				let raw = iter
					.next()
					.ok_or_else(|| TinError::InvalidOption(String::from("`-z` / `--z-scale` requires a number")))?;
				cfg.transform.z_scale = raw
					.parse::<f64>()
					.map_err(|_| TinError::InvalidOption(format!("invalid `--z-scale` value `{raw}`")))?;
			}
			"-e" | "--extrude-base" => {
				let raw = iter
					.next()
					.ok_or_else(|| TinError::InvalidOption(String::from("`-e` / `--extrude-base` requires a thickness")))?;
				let thickness = raw
					.parse::<f64>()
					.map_err(|_| TinError::InvalidOption(format!("invalid `--extrude-base` thickness `{raw}`")))?;
				cfg.transform.extrude_base_thickness = Some(thickness);
			}
			"-" => cfg.inputs.push(arg),
			other if other.starts_with('-') => {
				return Err(TinError::InvalidOption(format!(
					"unknown flag `{other}` (run `tin2stl --help` for usage)"
				)));
			}
			_ => cfg.inputs.push(arg),
		}
	}

	Ok(cfg)
}

fn process_one(input: &str, out_override: Option<&str>, cfg: &CliConfig) -> Result<(), TinError> {
	let mut mesh = if input == "-" {
		let stdin = io::stdin();
		parse_tin_reader(stdin.lock())?
	} else {
		let file = File::open(input)?;
		parse_tin_reader(BufReader::new(file))?
	};

	let stats = mesh.apply_transform(&cfg.transform)?;

	let solid_name = cfg.solid_name.clone().unwrap_or_else(|| {
		if input == "-" {
			String::from("tin")
		} else {
			Path::new(input).file_stem().and_then(|s| s.to_str()).unwrap_or("tin").to_owned()
		}
	});

	let dest = match out_override {
		Some(explicit) => explicit.to_owned(),
		None if input == "-" => String::from("-"),
		None => format!("{input}.stl"),
	};

	if dest == "-" {
		let stdout = io::stdout();
		write_stl(&mesh, cfg.format, &solid_name, stdout.lock())?;
	} else {
		let path = PathBuf::from(&dest);
		if let Some(parent) = path.parent()
			&& !parent.as_os_str().is_empty()
		{
			std::fs::create_dir_all(parent)?;
		}
		let out_file = File::create(&path)?;
		write_stl(&mesh, cfg.format, &solid_name, out_file)?;
	}

	if !cfg.quiet {
		let fmt_name = match cfg.format {
			StlFormat::Binary => "Binary STL",
			StlFormat::Ascii => "ASCII STL",
		};
		let size = stats.bounds.size();
		eprintln!(
			"[tin2stl] {input} -> {dest} ({fmt_name}, {} triangles, skipped {} degenerate, span {:.3} x {:.3} x {:.3})",
			stats.output_triangles, stats.skipped_degenerate, size.x, size.y, size.z
		);
	}

	Ok(())
}

fn run() -> Result<(), TinError> {
	let cfg = parse_cli_args(env::args().skip(1))?;

	if cfg.show_help {
		print!("{HELP_TEXT}");
		return Ok(());
	}
	if cfg.show_version {
		println!("tin2stl {}", env!("CARGO_PKG_VERSION"));
		return Ok(());
	}
	if cfg.inputs.is_empty() {
		eprint!("{HELP_TEXT}");
		return Err(TinError::InvalidOption(String::from(
			"at least one `<INPUT.tin>` path (or `-` for stdin) is required",
		)));
	}
	if cfg.out.is_some() && cfg.inputs.len() > 1 {
		return Err(TinError::InvalidOption(String::from(
			"`-o` / `--out` cannot be combined with multiple input files",
		)));
	}

	for input in &cfg.inputs {
		process_one(input, cfg.out.as_deref(), &cfg)?;
	}
	Ok(())
}

fn main() -> ExitCode {
	match run() {
		Ok(()) => ExitCode::SUCCESS,
		Err(err) => {
			eprintln!("error: {err}");
			ExitCode::FAILURE
		}
	}
}
