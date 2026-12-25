//! Sound and videos, by FFmpeg.

use crate::{Error, Options, Quality, Target};
use glint_core::media_tools::{self, Probe};
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

/// Writes the sound or the video at `path` as `target` to `made`.
///
/// # Errors
///
/// When FFmpeg isn't there, finds nothing to play in it, fails or is stopped.
pub(crate) fn convert(
    path: &Path,
    made: &Path,
    target: Target,
    options: Options,
    stop: &AtomicBool,
    part: &(dyn Fn(f32) + Sync),
) -> Result<(), Error> {
    let probe = media_tools::probe(path)?;
    let wanted = if target.is_sound() { &probe.audio } else { &probe.video };
    if wanted.is_empty() {
        return Err(media_tools::Error::NothingToPlay.into());
    }
    let h264 = match target {
        Target::Mp4 if !taken_over(&probe, target, options) => media_tools::h264_encoder()?,
        _ => String::new(),
    };
    if target == Target::Gif {
        return moving_picture(path, made, &probe, options, stop, part);
    }
    let mut command = reading(path)?;
    command.args(arguments(&probe, target, options, &h264)).arg(made);
    Ok(media_tools::run(command, probe.duration, stop, part)?)
}

/// FFmpeg with the file at `path` to read. A playlist in disguise can't have it open anything else.
///
/// # Errors
///
/// When FFmpeg isn't there.
fn reading(path: &Path) -> Result<Command, Error> {
    let mut command = media_tools::base()?;
    command.args([
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        media_tools::READ,
        "-i",
    ]);
    command.arg(path);
    Ok(command)
}

/// Writes the video at `path` as a GIF to `made`. Its colors are looked for first and put in a file: in one go FFmpeg
/// keeps the whole video in memory until it knows them.
///
/// # Errors
///
/// As [`convert`].
fn moving_picture(
    path: &Path,
    made: &Path,
    probe: &Probe,
    options: Options,
    stop: &AtomicBool,
    part: &(dyn Fn(f32) + Sync),
) -> Result<(), Error> {
    let colors = made.with_extension("colors.png");
    let size = options
        .most
        .map_or_else(String::new, |most| format!(",{}:flags=lanczos", scaled(most)));
    let done = (|| {
        let mut first = reading(path)?;
        first.args([
            "-map",
            "0:v:0",
            "-vf",
            &format!("fps=12{size},palettegen=stats_mode=diff"),
        ]);
        first.args(["-frames:v", "1", "-update", "1"]).arg(&colors);
        media_tools::run(first, probe.duration, stop, &|far| part(far / 2.))?;
        let mut second = reading(path)?;
        second.arg("-i").arg(&colors);
        second.args([
            "-filter_complex",
            &format!("[0:v:0]fps=12{size}[v];[v][1:v]paletteuse"),
            "-an",
        ]);
        second.arg(made);
        let rest = |far: f32| part(0.5 + far / 2.);
        Ok(media_tools::run(second, probe.duration, stop, &rest)?)
    })();
    let _ = std::fs::remove_file(&colors);
    done
}

/// The ways to place speakers that Opus knows. Films have others.
const FOR_OPUS: &str = "aformat=channel_layouts=7.1|5.1|stereo|mono";

/// Whether the video goes over as it is: it is of the kind already, and nobody asked for a smaller one.
fn taken_over(probe: &Probe, target: Target, options: Options) -> bool {
    let kind = match target {
        Target::Mp4 => "h264",
        Target::Hevc => "hevc",
        Target::WebM => "vp9",
        Target::Mkv => return true,
        _ => return false,
    };
    let smaller = options.most.is_some_and(|most| probe.width.min(probe.height) > most);
    probe.video == kind && !smaller && options.quality != Quality::Small
}

/// How a video is made smaller: its shorter side has at most `most` pixels, held upright or not.
fn scaled(most: u32) -> String {
    format!("scale='if(gt(iw,ih),-2,min(iw,{most}))':'if(gt(iw,ih),min(ih,{most}),-2)'")
}

/// One of three, by how well it is to be made.
const fn by(quality: Quality, small: &'static str, good: &'static str, best: &'static str) -> &'static str {
    match quality {
        Quality::Small => small,
        Quality::Good => good,
        Quality::Best => best,
    }
}

/// What FFmpeg is told between the file it reads and the one it writes. `h264` is the encoder this PC has for that.
fn arguments(probe: &Probe, target: Target, options: Options, h264: &str) -> Vec<OsString> {
    let quality = options.quality;
    let mut args: Vec<OsString> = Vec::new();
    let mut add = |more: &[&str]| args.extend(more.iter().map(OsString::from));
    match target {
        Target::Mp3 | Target::M4a | Target::Flac => {
            // The cover of an album is a video of one picture.
            add(&["-map", "0:a:0", "-map", "0:v:disp:attached_pic?", "-c:v", "copy"]);
            add(&["-disposition:v", "attached_pic"]);
        }
        Target::Opus | Target::Ogg | Target::Wav => add(&["-map", "0:a:0"]),
        Target::Mkv => add(&["-map", "0", "-map", "-0:d", "-c", "copy"]),
        _ => add(&["-map", "0:v:0", "-map", "0:a:0?"]),
    }
    // An Ogg file has its title with its sound, and not with the file.
    let in_ogg = probe.container.split(',').any(|name| name == "ogg");
    if in_ogg && !matches!(target, Target::Ogg | Target::Opus) {
        add(&["-map_metadata", "0:s:a:0"]);
    } else {
        add(&["-map_metadata", "0"]);
    }
    match target {
        Target::Mp3 => add(&["-c:a", "libmp3lame", "-q:a", by(quality, "5", "2", "0")]),
        Target::M4a => add(&["-c:a", "aac", "-b:a", by(quality, "128k", "192k", "256k")]),
        Target::Opus => {
            add(&["-c:a", "libopus", "-b:a", by(quality, "64k", "128k", "192k")]);
            add(&["-af", FOR_OPUS]);
        }
        // The subtitles of an MP4 are of a kind that only it has.
        Target::Mkv if probe.container.split(',').any(|name| name == "mp4") => add(&["-c:s", "srt"]),
        Target::Ogg => add(&["-c:a", "libvorbis", "-q:a", by(quality, "3", "6", "9")]),
        Target::Flac => add(&["-c:a", "flac"]),
        Target::Wav => add(&["-c:a", "pcm_s16le"]),
        Target::Mp4 | Target::Hevc | Target::WebM => {
            if taken_over(probe, target, options) {
                add(&["-c:v", "copy"]);
            } else {
                encoded(&mut add, target, quality, h264);
                // These encoders take only even sides.
                let even = "scale=trunc(iw/2)*2:trunc(ih/2)*2";
                match options.most {
                    Some(most) => add(&["-vf", &format!("{},{even}", scaled(most))]),
                    None => add(&["-vf", even]),
                }
            }
            if target == Target::Hevc {
                // What Apple's players look for.
                add(&["-tag:v", "hvc1"]);
            }
            let (kind, encoder) = if target == Target::WebM {
                ("opus", "libopus")
            } else {
                ("aac", "aac")
            };
            if probe.audio == kind && quality != Quality::Small {
                add(&["-c:a", "copy"]);
            } else {
                add(&["-c:a", encoder, "-b:a", by(quality, "96k", "160k", "192k")]);
                if kind == "opus" {
                    add(&["-af", FOR_OPUS]);
                }
            }
            if target != Target::WebM {
                add(&["-movflags", "+faststart"]);
            }
        }
        _ => {}
    }
    args
}

/// Which encoder makes the video, and how well.
fn encoded(add: &mut impl FnMut(&[&str]), target: Target, quality: Quality, h264: &str) {
    match target {
        Target::Hevc => {
            add(&[
                "-c:v",
                "libx265",
                "-crf",
                by(quality, "30", "26", "21"),
                "-preset",
                "fast",
            ]);
            add(&["-x265-params", "log-level=error", "-pix_fmt", "yuv420p"]);
        }
        Target::WebM => {
            add(&["-c:v", "libvpx-vp9", "-crf", by(quality, "38", "32", "24"), "-b:v", "0"]);
            add(&[
                "-row-mt",
                "1",
                "-cpu-used",
                "4",
                "-deadline",
                "good",
                "-pix_fmt",
                "yuv420p",
            ]);
        }
        _ => {
            add(&["-c:v", h264]);
            let level = by(quality, "28", "23", "18");
            match h264.rsplit('_').next().unwrap_or(h264) {
                "nvenc" => add(&[
                    "-rc", "vbr", "-cq", level, "-b:v", "0", "-preset", "p5", "-pix_fmt", "yuv420p",
                ]),
                "qsv" => add(&["-global_quality", level, "-pix_fmt", "nv12"]),
                "amf" => add(&["-rc", "cqp", "-qp_i", level, "-qp_p", level, "-pix_fmt", "yuv420p"]),
                _ => add(&["-crf", level, "-preset", "medium", "-pix_fmt", "yuv420p"]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(video: &str, audio: &str) -> Probe {
        Probe {
            video: video.into(),
            audio: audio.into(),
            width: 3840,
            height: 2160,
            ..Probe::default()
        }
    }

    fn said(probe: &Probe, target: Target, options: Options) -> String {
        let args = arguments(probe, target, options, "libx264");
        args.into_iter()
            .filter_map(|arg| arg.into_string().ok())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn what_is_of_the_kind_already_goes_over_as_it_is_unless_a_smaller_one_is_asked_for() {
        let plain = Options::default();
        let small = Options {
            quality: Quality::Small,
            ..plain
        };
        let less = Options {
            most: Some(1080),
            ..plain
        };
        let video = probe("h264", "aac");
        assert!(said(&video, Target::Mp4, plain).contains("-c:v copy -c:a copy"));
        assert!(said(&video, Target::Mp4, small).contains("-c:v libx264 -crf 28"));
        assert!(said(&video, Target::Mp4, less).contains("-c:v libx264 -crf 23"));
        assert!(said(&probe("mpeg4", "mp3"), Target::Mp4, plain).contains("-c:a aac"));
        assert!(said(&video, Target::Mkv, small).contains("-c copy"));
    }
}
