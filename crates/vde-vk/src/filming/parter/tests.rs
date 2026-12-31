mod drawn {
    use ash::vk;
    use vde_core::{DmaBuf, Rect, Size};

    use super::super::{PLANES, Parter, Planes};
    use crate::{
        Depth, Device, Instance, Parted,
        filming::{Change, Sheet, left_to, part_of, pass::Pass, stand_in::read_back, turn},
        memory::{InTwoPlanes, WHOLE, described},
    };

    const SCREEN: Size = Size {
        width: 24,
        height: 10,
    };
    const FILM: vk::Extent2D = vk::Extent2D {
        width: 16,
        height: 8,
    };

    const LIGHT_OF_A_PART: [u8; 128] = [
        128, 119, 64, 67, 91, 182, 63, 68, 172, 115, 183, 85, 193, 176, 122, 119, 144, 152, 161,
        48, 179, 161, 110, 51, 167, 113, 105, 186, 208, 76, 89, 74, 61, 116, 155, 53, 124, 110,
        195, 103, 163, 158, 174, 175, 126, 128, 134, 65, 128, 140, 66, 114, 53, 188, 110, 177, 90,
        103, 134, 117, 60, 124, 164, 131, 67, 151, 178, 113, 81, 54, 134, 163, 166, 177, 101, 139,
        95, 126, 109, 88, 80, 163, 128, 214, 74, 164, 110, 69, 46, 113, 70, 157, 151, 143, 121,
        149, 133, 64, 194, 106, 180, 177, 170, 179, 205, 86, 131, 205, 111, 189, 186, 130, 138,
        144, 108, 115, 195, 117, 188, 113, 160, 161, 189, 139, 46, 140, 198, 165,
    ];
    const COLOUR_OF_A_PART: [u8; 64] = [
        118, 108, 98, 143, 122, 96, 163, 131, 129, 144, 134, 153, 89, 149, 136, 172, 160, 111, 114,
        130, 124, 154, 127, 104, 136, 111, 108, 125, 154, 147, 101, 134, 156, 147, 132, 119, 149,
        141, 126, 142, 109, 104, 119, 154, 124, 142, 108, 140, 150, 129, 121, 148, 113, 126, 92,
        94, 90, 119, 109, 89, 130, 103, 97, 102,
    ];
    const LIGHT_OF_ALL_MADE_SMALLER: [u8; 128] = [
        117, 152, 155, 122, 71, 118, 165, 171, 122, 109, 139, 169, 108, 86, 117, 138, 90, 136, 152,
        151, 110, 167, 100, 161, 122, 165, 193, 107, 130, 142, 122, 152, 152, 175, 105, 146, 99,
        133, 170, 154, 154, 170, 122, 143, 130, 125, 135, 158, 93, 125, 114, 160, 116, 121, 153,
        165, 157, 135, 109, 134, 136, 162, 101, 143, 103, 106, 115, 153, 182, 160, 128, 125, 115,
        161, 148, 148, 136, 115, 84, 197, 123, 168, 139, 152, 143, 158, 176, 169, 161, 168, 108,
        190, 165, 103, 140, 154, 215, 148, 150, 162, 125, 166, 57, 153, 83, 72, 112, 101, 168, 137,
        106, 126, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16,
    ];
    const COLOUR_OF_ALL_MADE_SMALLER: [u8; 64] = [
        138, 161, 108, 133, 128, 129, 134, 115, 137, 139, 122, 147, 135, 138, 128, 117, 144, 134,
        149, 115, 139, 140, 130, 124, 108, 117, 135, 142, 121, 137, 137, 125, 136, 132, 132, 137,
        114, 131, 106, 113, 117, 119, 121, 116, 112, 122, 149, 146, 110, 133, 113, 121, 117, 114,
        125, 118, 137, 134, 147, 131, 114, 116, 123, 121,
    ];

    fn device() -> Device {
        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();
        let able = adapters.iter().find(|adapter| adapter.can_draw()).unwrap();

        instance.device_to_draw(able).unwrap()
    }

    fn noise(length: usize) -> Vec<u8> {
        let mut state = 0x2545_f491_u32;

        (0..length)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state.to_le_bytes()[1]
            })
            .collect()
    }

    fn filmed(part: Rect) -> [Vec<u8>; 2] {
        let device = device();
        let opened = &device.opened;
        let length = 4 * (SCREEN.width * SCREEN.height).unsigned_abs() as usize;

        let sheet = Sheet::in_memory(&device, SCREEN, Depth::Eight, &noise(length)).unwrap();

        let coded = described(FILM)
            .format(vk::Format::G8_B8R8_2PLANE_420_UNORM)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::TRANSFER_DST);
        let coded = unsafe { opened.raw.create_image(&coded, None) }.unwrap();
        let needs = unsafe { opened.raw.get_image_memory_requirements(coded) };
        let memory = opened
            .allocated(
                needs,
                &[vk::MemoryPropertyFlags::empty()],
                vk::MemoryAllocateInfo::default(),
            )
            .unwrap();

        unsafe { opened.raw.bind_image_memory(coded, memory, 0) }.unwrap();

        let mut parter = Parter::new(opened, FILM, part_of(SCREEN, part, FILM)).unwrap();

        parter
            .parts(&sheet.image, sheet.lent_to, Planes::Coded(coded))
            .unwrap();

        let planes = [0, 1].map(|at| read_back(opened, &parter.planes[at], PLANES[at].2).unwrap());

        unsafe {
            opened.raw.destroy_image(coded, None);
            opened.raw.free_memory(memory, None);
        }

        planes
    }

    fn parted_by_the_pass(
        source: Size,
        depth: Depth,
        bytes: &[u8],
        film: Size,
        format: u32,
    ) -> [Vec<u8>; 2] {
        let device = device();
        let opened = &device.opened;
        let extent = vk::Extent2D {
            width: film.width.unsigned_abs(),
            height: film.height.unsigned_abs(),
        };

        let sheet = Sheet::in_memory(&device, source, depth, bytes).unwrap();
        let onto = Parted::in_memory(&device, film, format).unwrap();
        let pass = Pass::new(opened, InTwoPlanes::of_code(format).unwrap()).unwrap();
        let whole = Rect::new(0, 0, source.width, source.height);

        let of_the_sheet = Change {
            image: sheet.image.raw,
            range: WHOLE,
            from: left_to(sheet.lent_to),
            to: pass.reads(),
        };
        let of_the_planes = onto.planes.iter().map(|plane| Change {
            image: plane.raw,
            range: WHOLE,
            from: pass.forgets(),
            to: pass.writes(),
        });

        pass.chooses(&sheet.image, &onto.planes);
        pass.begins().unwrap();
        turn(
            &opened.raw,
            pass.commands,
            of_the_planes.chain([of_the_sheet]),
        );
        pass.parts(&part_of(source, whole, extent), extent);

        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(pass.commands)];
        let asked = [vk::SubmitInfo2::default().command_buffer_infos(&commands)];

        unsafe {
            opened.raw.end_command_buffer(pass.commands).unwrap();
            opened
                .raw
                .queue_submit2(opened.queue, &asked, vk::Fence::null())
                .unwrap();
            opened.raw.device_wait_idle().unwrap();
        }

        onto.read(&device).unwrap()
    }

    fn assert_they_are(planes: &[Vec<u8>; 2], known: [&[u8]; 2]) {
        const CARDS_ROUND_BY: u8 = 1;

        for (plane, known) in planes.iter().zip(known) {
            assert_eq!(plane.len(), known.len());
            assert!(
                plane
                    .iter()
                    .zip(known)
                    .all(|(is, was)| is.abs_diff(*was) <= CARDS_ROUND_BY),
                "{plane:?} and not {known:?}"
            );
        }
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn a_film_is_parted_into_the_very_numbers_it_was() {
        let part = filmed(Rect::new(3, 1, 16, 8));
        let all = filmed(Rect::new(0, 0, SCREEN.width, SCREEN.height));

        assert_they_are(&part, [&LIGHT_OF_A_PART, &COLOUR_OF_A_PART]);
        assert_they_are(
            &all,
            [&LIGHT_OF_ALL_MADE_SMALLER, &COLOUR_OF_ALL_MADE_SMALLER],
        );
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn rows_by_turns_made_half_as_large_keep_half_their_light() {
        const SOURCE: Size = Size {
            width: 32,
            height: 16,
        };
        const FILM: Size = Size {
            width: 16,
            height: 8,
        };
        const KINDS: [(u32, Depth, u32, [[u16; 3]; 3]); 2] = [
            (
                DmaBuf::NV12,
                Depth::Eight,
                8,
                [[177, 128, 128], [50, 109, 210], [28, 210, 120]],
            ),
            (
                DmaBuf::P010,
                Depth::Ten,
                10,
                [[876, 512, 512], [277, 396, 927], [112, 927, 479]],
            ),
        ];
        const ROWS: [[u32; 3]; 3] = [[1, 1, 1], [1, 0, 0], [0, 0, 1]];
        const A_STEP: u16 = 1;

        for (format, depth, bits, wanted) in KINDS {
            let most = (1_u32 << bits) - 1;

            for (of, [luma, blue, red]) in ROWS.into_iter().zip(wanted) {
                let bytes: Vec<u8> = (0..SOURCE.height)
                    .flat_map(|row| {
                        let [r, g, b] = of.map(|channel| channel * most * (row % 2) as u32);

                        let packed = (r << (2 * bits) | g << bits | b).to_le_bytes();

                        std::iter::repeat_n(packed, SOURCE.width as usize)
                    })
                    .flatten()
                    .collect();

                let [light, colour] = parted_by_the_pass(SOURCE, depth, &bytes, FILM, format)
                    .map(|plane| samples(&plane, bits));

                assert!(
                    light.iter().all(|found| found.abs_diff(luma) <= A_STEP),
                    "{bits} bits, rows of {of:?}: {light:?} is not {luma}"
                );
                assert!(
                    colour
                        .as_chunks()
                        .0
                        .iter()
                        .all(|[u, v]| { u.abs_diff(blue) <= A_STEP && v.abs_diff(red) <= A_STEP }),
                    "{bits} bits, rows of {of:?}: {colour:?} is not {blue} and {red}"
                );
            }
        }
    }

    fn samples(plane: &[u8], bits: u32) -> Vec<u16> {
        if bits == 8 {
            return plane.iter().copied().map(u16::from).collect();
        }

        plane
            .as_chunks()
            .0
            .iter()
            .map(|sample| u16::from_le_bytes(*sample) / 64)
            .collect()
    }
}
