#![cfg(unix)]

use anyhow::Result;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn audit_checks_the_real_cli_path_and_caches_metadata() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let data = directory.path();
    fs::create_dir(data.join("roms"))?;
    for game in ["star.zip", "moon.7z", "bios.zip", "unknown.zip"] {
        fs::write(data.join("roms").join(game), [])?;
    }
    let mock = data.join("mock-mame");
    fs::write(
        &mock,
        r#"#!/bin/sh
case "$*" in
    -help)
        printf 'MAME v0.289 (test build)\n'
        ;;
    *-listxml*)
        printf 'scan\n' >> catalog-calls
        cat <<'XML'
<mame>
  <machine name="star"><description>Stars &amp; Sparks</description><year>1984</year></machine>
  <machine name="moon" cloneof="star"><description>Moon</description></machine>
  <machine name="bios" isbios="yes"><description>Test BIOS</description></machine>
</mame>
XML
        printf '%s\n' "No matching machines found for 'unknown'" >&2
        exit 5
        ;;
    *"-verifyroms star")
        printf 'romset star is good\n'
        ;;
    *"-verifyroms moon")
        printf 'missing parent ROM\n' >&2
        exit 2
        ;;
    *"-verifyroms "*)
        printf 'romset star is good\nmoon        : moon.bin (1024 bytes) - NOT FOUND (star)\nromset moon [star] is bad\n'
        exit 2
        ;;
    *)
        exit 1
        ;;
esac
"#,
    )?;
    fs::set_permissions(&mock, fs::Permissions::from_mode(0o755))?;
    for _ in 0..2 {
        let output = Command::new(env!("CARGO_BIN_EXE_insert-pizza"))
            .args(["--audit", "--mame"])
            .arg(&mock)
            .arg("--data-dir")
            .arg(data)
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report = String::from_utf8(output.stdout)?;
        assert!(report.contains("OK  star\tStars & Sparks"));
        assert!(report.contains("ISSUE  moon\tALSO NEEDS STAR.ZIP"), "{report}");
        assert!(report.contains("SKIP  bios"));
        assert!(report.contains("ISSUE  unknown\tMAME 0.289 HAS NO GAME BY THAT NAME"), "{report}");
    }
    assert_eq!(fs::read_to_string(data.join("catalog-calls"))?, "scan\n");

    let screenshot = data.join("verified-library.png");
    let output = Command::new(env!("CARGO_BIN_EXE_insert-pizza"))
        .env("SDL_VIDEODRIVER", "dummy")
        .env("SDL_RENDER_DRIVER", "software")
        .args(["--mame"])
        .arg(&mock)
        .arg("--data-dir")
        .arg(data)
        .arg("--screenshot")
        .arg(&screenshot)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(screenshot.is_file());
    // The settings database keeps the program's first name.
    let database = rusqlite::Connection::open(data.join("insert-pizza.sqlite3"))?;
    let mut statement = database.prepare("SELECT name, problem FROM audited_games ORDER BY name")?;
    let verified = statement
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // Games that do not play stay in the library, with the reason.
    let expected = [("moon", "files:1:0:star"), ("star", ""), ("unknown", "unknown")].map(|(name, problem)| (name.to_owned(), problem.to_owned()));
    assert_eq!(verified, expected);
    Ok(())
}
