pub const MOST_DESCRIPTOR_BYTES: usize = 4096;

const LONG_ITEM: u8 = 0xfe;
const USAGE_PAGE: u8 = 0x04;
const USAGE: u8 = 0x08;
const USAGE_MIN: u8 = 0x18;
const USAGE_MAX: u8 = 0x28;
const COLLECTION: u8 = 0xa0;
const END_COLLECTION: u8 = 0xc0;
const PUSH: u8 = 0xa4;
const POP: u8 = 0xb4;

const PAGE_GENERIC_DESKTOP: u32 = 0x0001;
const PAGE_LOGITECH_HIDPP: u32 = 0xff00;

const USAGE_MOUSE: u32 = 0x0002;
const USAGE_KEYBOARD: u32 = 0x0006;
const USAGE_HIDPP_SHORT: u32 = 0x0001;
const USAGE_HIDPP_LONG: u32 = 0x0002;
const USAGE_HIDPP_VERY_LONG: u32 = 0x0004;

const MOST_PUSH_DEPTH: usize = 16;
const MOST_LOCAL_USAGES: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DescriptorSummary {
    pub hidpp_short: bool,
    pub hidpp_long: bool,
    pub hidpp_very_long: bool,
    pub has_mouse: bool,
    pub has_keyboard: bool,
}

impl DescriptorSummary {
    pub const fn speaks_hidpp(self) -> bool {
        self.hidpp_long
    }
}

pub fn inspect_descriptor(raw: &[u8]) -> DescriptorSummary {
    if raw.len() > MOST_DESCRIPTOR_BYTES {
        return DescriptorSummary::default();
    }

    let mut summary = DescriptorSummary::default();
    let mut usage_page: u32 = 0;
    let mut page_stack: Vec<u32> = Vec::new();
    let mut local_usages: Vec<u32> = Vec::new();
    let mut usage_min: Option<u32> = None;
    let mut usage_max: Option<u32> = None;
    let mut depth: usize = 0;
    let mut left = raw;

    while let Some((&header, rest)) = left.split_first() {
        let (data, next) = if header == LONG_ITEM {
            let Some((&size, tail)) = rest.split_first() else {
                break;
            };
            let skip = usize::from(size) + 1;

            let Some((_, after)) = tail.split_at_checked(skip) else {
                break;
            };

            left = after;
            continue;
        } else {
            let length = [0, 1, 2, 4][usize::from(header & 0x03)];
            let Some((data, after)) = rest.split_at_checked(length) else {
                break;
            };

            (data, after)
        };

        let value = data
            .iter()
            .rev()
            .fold(0_u32, |acc, &byte| (acc << 8) | u32::from(byte));
        let tag = header & !0x03;

        match tag {
            USAGE_PAGE => usage_page = value,

            USAGE => {
                if local_usages.len() < MOST_LOCAL_USAGES {
                    let full = if data.len() == 4 {
                        value
                    } else {
                        (usage_page << 16) | (value & 0xffff)
                    };

                    local_usages.push(full);
                }
            }

            USAGE_MIN => usage_min = Some(value),
            USAGE_MAX => usage_max = Some(value),

            PUSH => {
                if page_stack.len() < MOST_PUSH_DEPTH {
                    page_stack.push(usage_page);
                }
            }

            POP => {
                if let Some(previous) = page_stack.pop() {
                    usage_page = previous;
                }
            }

            COLLECTION => {
                if depth == 0 {
                    record_top_level(
                        &mut summary,
                        usage_page,
                        &local_usages,
                        usage_min,
                        usage_max,
                    );
                }

                depth = depth.saturating_add(1);
                local_usages.clear();
                usage_min = None;
                usage_max = None;
            }

            END_COLLECTION => {
                depth = depth.saturating_sub(1);
                local_usages.clear();
                usage_min = None;
                usage_max = None;
            }

            _ if (header & 0x0c) == 0 => {
                local_usages.clear();
                usage_min = None;
                usage_max = None;
            }

            _ => {}
        }

        left = next;
    }

    summary
}

fn record_top_level(
    summary: &mut DescriptorSummary,
    usage_page: u32,
    local_usages: &[u32],
    usage_min: Option<u32>,
    usage_max: Option<u32>,
) {
    let mut record = |page: u32, usage: u32| match (page, usage) {
        (PAGE_LOGITECH_HIDPP, USAGE_HIDPP_SHORT) => summary.hidpp_short = true,
        (PAGE_LOGITECH_HIDPP, USAGE_HIDPP_LONG) => summary.hidpp_long = true,
        (PAGE_LOGITECH_HIDPP, USAGE_HIDPP_VERY_LONG) => summary.hidpp_very_long = true,
        (PAGE_GENERIC_DESKTOP, USAGE_MOUSE) => summary.has_mouse = true,
        (PAGE_GENERIC_DESKTOP, USAGE_KEYBOARD) => summary.has_keyboard = true,
        _ => {}
    };

    for &full in local_usages {
        record(full >> 16, full & 0xffff);
    }

    if let (Some(min), Some(max)) = (usage_min, usage_max)
        && min <= max
        && max - min <= 32
    {
        for usage in min..=max {
            record(usage_page, usage);
        }
    }
}
