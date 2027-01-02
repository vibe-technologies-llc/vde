pub const MOST_DESCRIPTOR_BYTES: usize = 4096;

const LONG_ITEM: u8 = 0xfe;
const USAGE_PAGE: u8 = 0x04;
const USAGE: u8 = 0x08;
const USAGE_MIN: u8 = 0x18;
const USAGE_MAX: u8 = 0x28;
const REPORT_ID: u8 = 0x84;
const COLLECTION: u8 = 0xa0;
const END_COLLECTION: u8 = 0xc0;
const PUSH: u8 = 0xa4;
const POP: u8 = 0xb4;

pub const PAGE_GENERIC_DESKTOP: u16 = 0x0001;
pub const PAGE_LOGITECH_HIDPP: u16 = 0xff00;

const USAGE_MOUSE: u32 = 0x0002;
const USAGE_KEYBOARD: u32 = 0x0006;
const USAGE_HIDPP_SHORT: u32 = 0x0001;
const USAGE_HIDPP_LONG: u32 = 0x0002;
const USAGE_HIDPP_VERY_LONG: u32 = 0x0004;

const MOST_PUSH_DEPTH: usize = 16;
const MOST_LOCAL_USAGES: usize = 64;
const MOST_USAGE_PAGES: usize = 16;
const MOST_REPORT_IDS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DescriptorSummary {
    pub hidpp_short: bool,
    pub hidpp_long: bool,
    pub hidpp_very_long: bool,
    pub has_mouse: bool,
    pub has_keyboard: bool,
    pub has_vendor_page: bool,
    pub usage_pages: [u16; MOST_USAGE_PAGES],
    pub usage_page_count: u8,
    pub report_ids: [u8; MOST_REPORT_IDS],
    pub report_id_count: u8,
}

impl DescriptorSummary {
    pub const fn speaks_hidpp(self) -> bool {
        self.hidpp_long
    }

    pub fn has_usage_page(&self, page: u16) -> bool {
        let count = usize::from(self.usage_page_count).min(MOST_USAGE_PAGES);

        self.usage_pages[..count].contains(&page)
    }

    pub fn has_report_id(&self, id: u8) -> bool {
        let count = usize::from(self.report_id_count).min(MOST_REPORT_IDS);

        self.report_ids[..count].contains(&id)
    }

    pub const fn with_usage_page(mut self, page: u16) -> Self {
        let mut index = 0;
        let count = self.usage_page_count as usize;

        while index < count && index < MOST_USAGE_PAGES {
            if self.usage_pages[index] == page {
                if page >= 0xff00 {
                    self.has_vendor_page = true;
                }

                return self;
            }

            index += 1;
        }

        if count < MOST_USAGE_PAGES {
            self.usage_pages[count] = page;
            self.usage_page_count += 1;
        }

        if page >= 0xff00 {
            self.has_vendor_page = true;
        }

        self
    }

    pub const fn with_report_id(mut self, id: u8) -> Self {
        if id == 0 {
            return self;
        }

        let mut index = 0;
        let count = self.report_id_count as usize;

        while index < count && index < MOST_REPORT_IDS {
            if self.report_ids[index] == id {
                return self;
            }

            index += 1;
        }

        if count < MOST_REPORT_IDS {
            self.report_ids[count] = id;
            self.report_id_count += 1;
        }

        self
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
            USAGE_PAGE => {
                usage_page = value;

                if let Ok(page) = u16::try_from(value)
                    && page >= 0xff00
                {
                    summary = summary.with_usage_page(page);
                }
            }

            REPORT_ID => {
                if let Ok(id) = u8::try_from(value) {
                    summary = summary.with_report_id(id);
                }
            }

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
    let mut record = |page: u32, usage: u32| {
        if let Ok(page_u16) = u16::try_from(page) {
            *summary = summary.with_usage_page(page_u16);
        }

        match (page, usage) {
            (page, USAGE_HIDPP_SHORT) if page == u32::from(PAGE_LOGITECH_HIDPP) => {
                summary.hidpp_short = true;
            }

            (page, USAGE_HIDPP_LONG) if page == u32::from(PAGE_LOGITECH_HIDPP) => {
                summary.hidpp_long = true;
            }

            (page, USAGE_HIDPP_VERY_LONG) if page == u32::from(PAGE_LOGITECH_HIDPP) => {
                summary.hidpp_very_long = true;
            }

            (page, USAGE_MOUSE) if page == u32::from(PAGE_GENERIC_DESKTOP) => {
                summary.has_mouse = true;
            }

            (page, USAGE_KEYBOARD) if page == u32::from(PAGE_GENERIC_DESKTOP) => {
                summary.has_keyboard = true;
            }

            _ => {}
        }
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
