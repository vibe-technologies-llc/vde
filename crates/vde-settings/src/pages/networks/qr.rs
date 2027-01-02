use std::{path::Path, thread};

use qrcodegen::{QrCode, QrCodeEcc};
use rqrr::PreparedImage;
use vde_core::{Drawing, Picture, Pixels, Secret, Size};
use vde_status::WireGuard;

use crate::words;

#[derive(Clone, Debug)]
pub enum Decoded {
    Tunnel(WireGuard),
    SomethingElse,
    Nothing,
}

#[derive(Debug, thiserror::Error)]
pub enum NotReadable {
    #[error("{}", words::vpn_picture_unreadable())]
    NoPicture(#[source] vde_picture::Error),
    #[error("{}", words::vpn_picture_without_a_code())]
    NoCode,
    #[error("{}", words::vpn_picture_of_something_else())]
    NotATunnel(#[source] vde_status::NotRead),
}

pub fn read(path: &Path) -> Result<WireGuard, NotReadable> {
    const SIDES: [u32; 2] = [1024, 2048];

    let name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();

    for side in SIDES {
        let picture =
            vde_picture::read_outside(path, side, false).map_err(NotReadable::NoPicture)?;

        if let Some(text) = found_apart(picture) {
            return WireGuard::parsed(&name, text.reveal()).map_err(NotReadable::NotATunnel);
        }
    }

    Err(NotReadable::NoCode)
}

pub fn read_frame(picture: &Picture, is_mirrored: bool) -> Decoded {
    let Some(text) = found_in_gray(picture, is_mirrored) else {
        return Decoded::Nothing;
    };

    match WireGuard::parsed("", text.reveal()) {
        Ok(tunnel) => Decoded::Tunnel(tunnel),
        Err(_) => Decoded::SomethingElse,
    }
}

pub fn drawn(text: &Secret) -> Option<Picture> {
    const QUIET: i32 = 4;
    const USUAL: i32 = 320;

    let code = QrCode::encode_binary(text.reveal().as_bytes(), QrCodeEcc::Low).ok()?;
    let across = code.size() + 2 * QUIET;

    Picture::of_a_drawing(
        USUAL,
        Drawing {
            fitted: &[],
            draw: Box::new(move |side| {
                let dot = (side / across).max(1);
                let begins = (side - dot * across) / 2;

                let at = |along: i32| (along - begins).div_euclid(dot) - QUIET;

                let bytes = (0..side * side)
                    .flat_map(|place| {
                        let is_dark = code.get_module(at(place % side), at(place / side));
                        let shade = if is_dark { 0 } else { u8::MAX };

                        [shade, shade, shade, u8::MAX]
                    })
                    .collect();

                Some(Pixels {
                    size: Size {
                        width: side,
                        height: side,
                    },
                    bytes,
                })
            }),
        },
    )
}

fn found_apart(picture: Picture) -> Option<Secret> {
    thread::spawn(move || found_in(&picture)).join().ok()?
}

fn found_in_gray(picture: &Picture, is_mirrored: bool) -> Option<Secret> {
    const MAX_WIDE: usize = 1280;

    let size = picture.size;
    let (wide, tall) = (
        usize::try_from(size.width).ok()?,
        usize::try_from(size.height).ok()?,
    );

    if wide == 0 || tall == 0 {
        return None;
    }

    let bytes: &[u8] = picture.bytes.as_ref();
    let expected = wide.checked_mul(tall)?.checked_mul(Pixels::BYTES_OF_ONE)?;

    if bytes.len() < expected {
        return None;
    }

    let step = if wide > MAX_WIDE { 2 } else { 1 };
    let (out_wide, out_tall) = (wide / step, tall / step);

    if out_wide == 0 || out_tall == 0 {
        return None;
    }

    let mut gray = vec![u8::MAX; out_wide * out_tall];
    let row_bytes = wide * Pixels::BYTES_OF_ONE;

    for y in 0..out_tall {
        let row_from = &bytes[y * step * row_bytes..][..row_bytes];
        let pixels = row_from.as_chunks::<{ Pixels::BYTES_OF_ONE }>().0;
        let row_into = &mut gray[y * out_wide..][..out_wide];

        for (x, into) in row_into.iter_mut().enumerate() {
            let src_x = if is_mirrored {
                wide - 1 - x * step
            } else {
                x * step
            };
            let [b, g, r, _] = pixels[src_x];

            *into = ((u32::from(b) + 2 * u32::from(g) + u32::from(r)) >> 2) as u8;
        }
    }

    let find = |flip: bool, invert: bool| {
        let mut prepared = PreparedImage::prepare_from_greyscale(out_wide, out_tall, |x, y| {
            let at = if flip { out_wide - 1 - x } else { x };
            let shade = gray[y * out_wide + at];

            if invert { u8::MAX - shade } else { shade }
        });

        prepared
            .detect_grids()
            .iter()
            .find_map(|grid| grid.decode().ok())
            .map(|(_, text)| Secret::new(text))
    };

    find(false, false)
        .or_else(|| find(true, false))
        .or_else(|| find(false, true))
        .or_else(|| find(true, true))
}

fn found_in(picture: &Picture) -> Option<Secret> {
    let size = picture.size;
    let (wide, tall) = (
        usize::try_from(size.width).ok()?,
        usize::try_from(size.height).ok()?,
    );
    let bytes: &[u8] = picture.bytes.as_ref();

    let light_at = |x: usize, y: usize| {
        let pixel = bytes.get((y * wide + x) * Pixels::BYTES_OF_ONE..);

        pixel.and_then(|pixel| pixel.first_chunk::<4>()).map_or(
            u8::MAX,
            |[one, two, three, opaque]| {
                let painted = u32::from(*one) + 2 * u32::from(*two) + u32::from(*three);

                (painted / 4) as u8 + (u8::MAX - opaque)
            },
        )
    };

    [false, true].into_iter().find_map(|is_reversed| {
        let mut prepared = PreparedImage::prepare_from_greyscale(wide, tall, |x, y| {
            if is_reversed {
                u8::MAX - light_at(x, y)
            } else {
                light_at(x, y)
            }
        });

        prepared
            .detect_grids()
            .iter()
            .find_map(|grid| grid.decode().ok())
            .map(|(_, text)| Secret::new(text))
    })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::Path, process};

    use vde_core::{Pixels, Secret, Size};
    use vde_picture::write_a_png;

    use super::{NotReadable, drawn, read};

    const TUNNEL: &str = "[Interface]\n\
        PrivateKey = dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=\n\
        Address = 10.8.0.2/32, fd08::2/128\nDNS = 10.8.0.1\n\n\
        [Peer]\nPublicKey = 3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=\n\
        PresharedKey = XasIfmJKikt54X+Lg4AO5m87sSkmGLb9HC+LJ/+I4Os=\n\
        AllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = vpn.example.com:51820\n";

    fn in_a_folder(name: &str, checks: impl FnOnce(&Path)) {
        let folder = env::temp_dir().join(format!("vde-qr-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        checks(&folder);
        fs::remove_dir_all(folder).unwrap();
    }

    fn pictured(text: &str, path: &Path, is_reversed: bool) {
        let picture = drawn(&Secret::of(text)).unwrap();
        let mut pixels = picture.drawn_at(640).unwrap();

        if is_reversed {
            for pixel in pixels.bytes.as_chunks_mut::<4>().0 {
                for shade in &mut pixel[..3] {
                    *shade = u8::MAX - *shade;
                }
            }
        }

        write_a_png(&pixels, fs::File::create(path).unwrap()).unwrap();
    }

    #[test]
    fn what_is_shown_for_a_phone_is_read_from_a_picture_of_it() {
        in_a_folder("shown", |folder| {
            for is_reversed in [false, true] {
                let path = folder.join("Office.png");

                pictured(TUNNEL, &path, is_reversed);

                let tunnel = read(&path).unwrap();

                assert_eq!(tunnel.name, "Office");
                assert_eq!(tunnel.written().reveal(), TUNNEL);
            }
        });
    }

    #[test]
    fn a_picture_without_a_tunnel_says_what_is_wrong_with_it() {
        in_a_folder("other", |folder| {
            let (other, empty, broken) = (
                folder.join("other.png"),
                folder.join("empty.png"),
                folder.join("broken.png"),
            );
            let nothing = Pixels::clear(Size {
                width: 200,
                height: 120,
            });

            pictured("https://example.com", &other, false);
            write_a_png(&nothing, fs::File::create(&empty).unwrap()).unwrap();
            fs::write(&broken, "no picture").unwrap();

            assert!(matches!(read(&other), Err(NotReadable::NotATunnel(_))));
            assert!(matches!(read(&empty), Err(NotReadable::NoCode)));
            assert!(matches!(read(&broken), Err(NotReadable::NoPicture(_))));
        });
    }

    #[test]
    fn more_than_a_code_holds_is_not_drawn() {
        assert!(drawn(&Secret::of(&"a".repeat(2953))).is_some());
        assert!(drawn(&Secret::of(&"a".repeat(2954))).is_none());
    }
}
